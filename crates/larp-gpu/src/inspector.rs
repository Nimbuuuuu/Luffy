//! Optional zero-overhead-when-disabled **Luffy Inspector** developer runtime companion.
//!
//! When `LARP_INSPECTOR=1`, `LARP_VALIDATOR_LOG` is set, or Inspector is enabled at runtime:
//! - Maintains bounded 30-second rolling telemetry and sanitized input ring buffers.
//! - Monitors GPU/CPU frame times, pass timings, VRAM/RAM, Pool::Copies & Streamed residency,
//!   shader/PSO compilation counters, sync waits, internal/output resolution, and active settings.
//! - Evaluates visual anomalies (`capture::recent_anomalies`) and runtime anomalies
//!   (`SevereFrameSpike`, `MemoryPressure`, `PipelineStall`, `TemporalHistoryCorruption`).
//! - Captures game-swapchain-only bug bundles (`screenshot.png` + `metadata.json` +
//!   `telemetry-30s.jsonl` + `inputs-30s.json` + `render-state.json` + `runtime-log-tail.txt`)
//!   on conflict-safe developer hotkeys (`Ctrl+Shift+F8..F11` defaults) or IPC commands,
//!   with zero personal data or unrelated application capture.
//! - Emits AI-friendly structured telemetry/anomalies to `<inspector_dir>/live-status.json`
//!   and `<inspector_dir>/inspector-events.jsonl`.

use std::collections::{HashMap, VecDeque};
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::{D3D12_PLACED_SUBRESOURCE_FOOTPRINT, ID3D12Resource};

use crate::capture;
use crate::validator::{json_escape, now_ms};

/// Rolling history retention window (30 seconds).
pub const ROLLING_WINDOW_MS: u64 = 30_000;
/// Hard entry cap on the 30-second ring buffers so high-FPS scenes stay bounded.
pub const MAX_RING_ENTRIES: usize = 4096;
/// Interval between atomic `live-status.json` flushes.
const LIVE_STATUS_INTERVAL_MS: u64 = 250;

/// Fast-path state: 0 = uninitialized, 1 = disabled, 2 = enabled.
static STATE: AtomicU8 = AtomicU8::new(0);
static RECORDING_ACTIVE: AtomicBool = AtomicBool::new(true);
static AUTO_CAPTURE_ANOMALY: AtomicBool = AtomicBool::new(false);
static SCREENSHOT_PENDING: AtomicBool = AtomicBool::new(false);
static SCENE_COUNTER: AtomicU64 = AtomicU64::new(0);
static START_INSTANT: OnceLock<Instant> = OnceLock::new();
static RUNTIME_INIT_MS: OnceLock<u64> = OnceLock::new();
static FIRST_FRAME_MS: OnceLock<u64> = OnceLock::new();
static PLAYABLE_WORLD_MS: OnceLock<u64> = OnceLock::new();

static WORKER_TX: OnceLock<Option<SyncSender<WorkerMsg>>> = OnceLock::new();
static RESOLVED_DIR: OnceLock<Option<PathBuf>> = OnceLock::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorAction {
    CaptureBug,
    ToggleRecording,
    MarkScene,
    ExportBundle,
}

impl InspectorAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CaptureBug => "capture_bug",
            Self::ToggleRecording => "toggle_recording",
            Self::MarkScene => "mark_scene",
            Self::ExportBundle => "export_bundle",
        }
    }
}

/// Configurable chord for a developer hotkey (Modifier + Virtual Key).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotkeyBinding {
    pub vk: u8,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl HotkeyBinding {
    pub const fn new(vk: u8, ctrl: bool, shift: bool, alt: bool) -> Self {
        Self { vk, ctrl, shift, alt }
    }

    pub fn matches(&self, vk: u8, ctrl: bool, shift: bool, alt: bool) -> bool {
        self.vk == vk && self.ctrl == ctrl && self.shift == shift && self.alt == alt
    }

    pub fn format_label(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.shift {
            parts.push("Shift");
        }
        if self.alt {
            parts.push("Alt");
        }
        let key = vk_to_name(self.vk);
        parts.push(key);
        parts.join("+")
    }

    pub fn parse(spec: &str) -> Option<Self> {
        let mut ctrl = false;
        let mut shift = false;
        let mut alt = false;
        let mut vk = None;
        for token in spec.split('+').map(str::trim).filter(|t| !t.is_empty()) {
            match token.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => ctrl = true,
                "shift" => shift = true,
                "alt" => alt = true,
                other => vk = parse_vk_name(other),
            }
        }
        vk.map(|vk| Self { vk, ctrl, shift, alt })
    }
}

/// Default bindings use `Ctrl+Shift+F8..F11` because runtime `larp-hle` already binds
/// bare F6/F7 (`capture`), F8 (`passrec` + vehicle auto-center), F9 (`overlay::perf`),
/// and F10 (`settings::menu::TOGGLE`). Users may opt into bare keys via `LARP_INSPECTOR_HOTKEYS=bare`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotkeyConfig {
    pub bug_capture: HotkeyBinding,
    pub toggle_recording: HotkeyBinding,
    pub mark_scene: HotkeyBinding,
    pub export_bundle: HotkeyBinding,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            bug_capture: HotkeyBinding::new(0x77, true, true, false),      // Ctrl+Shift+F8
            toggle_recording: HotkeyBinding::new(0x78, true, true, false), // Ctrl+Shift+F9
            mark_scene: HotkeyBinding::new(0x79, true, true, false),       // Ctrl+Shift+F10
            export_bundle: HotkeyBinding::new(0x7A, true, true, false),    // Ctrl+Shift+F11
        }
    }
}

impl HotkeyConfig {
    pub fn bare_f_keys() -> Self {
        Self {
            bug_capture: HotkeyBinding::new(0x77, false, false, false),      // F8
            toggle_recording: HotkeyBinding::new(0x78, false, false, false), // F9
            mark_scene: HotkeyBinding::new(0x79, false, false, false),       // F10
            export_bundle: HotkeyBinding::new(0x7A, false, false, false),    // F11
        }
    }

    pub fn match_key(&self, vk: u8, ctrl: bool, shift: bool, alt: bool) -> Option<InspectorAction> {
        if self.bug_capture.matches(vk, ctrl, shift, alt) {
            Some(InspectorAction::CaptureBug)
        } else if self.toggle_recording.matches(vk, ctrl, shift, alt) {
            Some(InspectorAction::ToggleRecording)
        } else if self.mark_scene.matches(vk, ctrl, shift, alt) {
            Some(InspectorAction::MarkScene)
        } else if self.export_bundle.matches(vk, ctrl, shift, alt) {
            Some(InspectorAction::ExportBundle)
        } else {
            None
        }
    }

    pub fn apply_spec(&mut self, spec: &str) {
        let trimmed = spec.trim();
        if trimmed.eq_ignore_ascii_case("bare") {
            *self = Self::bare_f_keys();
            return;
        }
        if trimmed.eq_ignore_ascii_case("default") {
            *self = Self::default();
            return;
        }
        for pair in trimmed.split([',', ';']) {
            let Some((k, v)) = pair.split_once('=') else { continue };
            let Some(binding) = HotkeyBinding::parse(v) else { continue };
            match k.trim().to_ascii_lowercase().as_str() {
                "bug" | "capture" | "bug_capture" => self.bug_capture = binding,
                "rec" | "record" | "toggle_recording" => self.toggle_recording = binding,
                "scene" | "mark" | "mark_scene" => self.mark_scene = binding,
                "bundle" | "export" | "export_bundle" => self.export_bundle = binding,
                _ => {}
            }
        }
    }
}

fn parse_vk_name(name: &str) -> Option<u8> {
    match name {
        "f1" => Some(0x70),
        "f2" => Some(0x71),
        "f3" => Some(0x72),
        "f4" => Some(0x73),
        "f5" => Some(0x74),
        "f6" => Some(0x75),
        "f7" => Some(0x76),
        "f8" => Some(0x77),
        "f9" => Some(0x78),
        "f10" => Some(0x79),
        "f11" => Some(0x7A),
        "f12" => Some(0x7B),
        "pause" => Some(0x13),
        "insert" | "ins" => Some(0x2D),
        "home" => Some(0x24),
        "end" => Some(0x23),
        "pgup" => Some(0x21),
        "pgdn" => Some(0x22),
        s if s.len() == 1 => {
            let b = s.as_bytes()[0];
            if b.is_ascii_alphanumeric() {
                Some(b.to_ascii_uppercase())
            } else {
                None
            }
        }
        _ => None,
    }
}

fn vk_to_name(vk: u8) -> &'static str {
    match vk {
        0x70 => "F1",
        0x71 => "F2",
        0x72 => "F3",
        0x73 => "F4",
        0x74 => "F5",
        0x75 => "F6",
        0x76 => "F7",
        0x77 => "F8",
        0x78 => "F9",
        0x79 => "F10",
        0x7A => "F11",
        0x7B => "F12",
        0x13 => "Pause",
        0x2D => "Insert",
        0x24 => "Home",
        0x23 => "End",
        0x21 => "PgUp",
        0x22 => "PgDn",
        _ => "Key",
    }
}

/// Sanitized single-frame telemetry snapshot for live monitoring and 30s rolling capture.
#[derive(Debug, Clone, serde::Serialize)]
pub struct TelemetrySample {
    pub ts_ms: u64,
    pub frame: u64,
    pub rendered_fps: f64,
    pub displayed_fps: f64,
    pub dt_ms: f64,
    pub fg_multiplier: u32,
    pub fg_backend: &'static str,
    pub cpu_submit_ms: f64,
    pub gpu_wait_ms: f64,
    pub present_ms: f64,
    pub thin_wait_ms: f64,
    pub pso_wait_ms: f64,
    pub reflex_ms: f64,
    pub frame_wait_ms: f64,
    pub heapfeed_ms: f64,
    pub copies_ms: f64,
    pub draws: u64,
    pub made_pso: u64,
    pub loaded_pso: u64,
    pub making_pso: u64,
    pub waiting_pso: u64,
    pub vram_used_mb: f64,
    pub vram_budget_mb: f64,
    pub vram_target_mb: f64,
    pub copies_pool_mb: f64,
    pub streamed_pool_mb: f64,
    pub textures_pool_mb: f64,
    pub rt_pool_mb: f64,
    pub ram_working_set_mb: f64,
    pub ram_private_commit_mb: f64,
    pub pressure_level: u32,
    pub texture_drop: u32,
    pub internal_res: [u32; 2],
    pub internal_res_known: bool,
    pub output_res: [u32; 2],
    pub upscaler: &'static str,
    pub rt_active: bool,
    pub state: &'static str,
    pub scene_marker: String,
}

/// Sanitized controller / hotkey / non-text button input event (zero PII or keylog characters).
#[derive(Debug, Clone)]
pub struct InputEventRecord {
    pub ts_ms: u64,
    pub frame: u64,
    pub kind: &'static str,
    pub code: String,
    pub detail: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct GpuPassSnapshot {
    pub name: String,
    pub queue: String,
    pub avg_ms: f64,
    pub stretches: f64,
    pub longest_ms: f64,
    pub is_rt: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct GpuPassSummary {
    pub ts_ms: u64,
    pub frames: f64,
    pub gfx_ms: f64,
    pub compute_ms: f64,
    pub rt_ms: f64,
    pub passes: Vec<GpuPassSnapshot>,
}

#[derive(Debug, Clone)]
pub struct InspectorAnomaly {
    pub ts_ms: u64,
    pub frame: u64,
    pub kind: &'static str,
    pub severity: &'static str,
    pub detail: String,
    pub auto_captured_bundle: Option<String>,
}

#[derive(Debug, Clone)]
struct GpuMetadata {
    adapter_name: String,
    vendor_id: u32,
    device_id: u32,
    dedicated_vram_mb: u64,
    driver_version: String,
    build_id: String,
    effective_settings_json: String,
}

impl Default for GpuMetadata {
    fn default() -> Self {
        let build = option_env!("LUFFY_BUILD_ID")
            .or(option_env!("VODKA_BUILD_ID"))
            .unwrap_or("dev")
            .to_owned();
        Self {
            adapter_name: "NVIDIA RTX (uninitialized)".to_owned(),
            vendor_id: 0x10de,
            device_id: 0,
            dedicated_vram_mb: 0,
            driver_version: String::new(),
            build_id: build,
            effective_settings_json: "{}".to_owned(),
        }
    }
}

struct InspectorStore {
    hotkeys: HotkeyConfig,
    telemetry: VecDeque<TelemetrySample>,
    inputs: VecDeque<InputEventRecord>,
    anomalies: VecDeque<InspectorAnomaly>,
    passes: Option<GpuPassSummary>,
    meta: GpuMetadata,
    active_scene: String,
    last_live_flush: Instant,
    last_capture_anomaly_frame: u64,
    last_spike_ms: u64,
    last_pressure_ms: u64,
    last_pso_stall_ms: u64,
    last_mean_luma: Option<f32>,
    pending_screenshot_dir: Option<PathBuf>,
    last_bundle_dir: Option<PathBuf>,
    custom_dir: Option<PathBuf>,
}

impl InspectorStore {
    fn new() -> Self {
        let mut hotkeys = HotkeyConfig::default();
        if let Ok(spec) = std::env::var("LARP_INSPECTOR_HOTKEYS") {
            hotkeys.apply_spec(&spec);
        }
        Self {
            hotkeys,
            telemetry: VecDeque::with_capacity(512),
            inputs: VecDeque::with_capacity(256),
            anomalies: VecDeque::with_capacity(128),
            passes: None,
            meta: GpuMetadata::default(),
            active_scene: String::new(),
            last_live_flush: Instant::now()
                .checked_sub(Duration::from_secs(10))
                .unwrap_or_else(Instant::now),
            last_capture_anomaly_frame: 0,
            last_spike_ms: 0,
            last_pressure_ms: 0,
            last_pso_stall_ms: 0,
            last_mean_luma: None,
            pending_screenshot_dir: None,
            last_bundle_dir: None,
            custom_dir: None,
        }
    }
}

static STORE: OnceLock<Mutex<InspectorStore>> = OnceLock::new();

fn store() -> &'static Mutex<InspectorStore> {
    STORE.get_or_init(|| Mutex::new(InspectorStore::new()))
}

enum WorkerMsg {
    EventLine(String),
    LiveStatus { path: PathBuf, json: String },
    WriteFile { path: PathBuf, contents: String },
}

fn ensure_dir_configured() -> Option<PathBuf> {
    if let Ok(guard) = store().try_lock()
        && let Some(dir) = &guard.custom_dir
    {
        return Some(dir.clone());
    }
    inspector_dir().cloned()
}

/// Resolves the canonical Inspector output directory if enabled/configured.
pub fn inspector_dir() -> Option<&'static PathBuf> {
    RESOLVED_DIR
        .get_or_init(|| {
            let explicit = std::env::var_os("LARP_INSPECTOR_DIR")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from);
            if explicit.is_some() {
                return explicit;
            }
            if let Some(val_log) = std::env::var_os("LARP_VALIDATOR_LOG")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                && let Some(parent) = val_log.parent()
                && !parent.as_os_str().is_empty()
            {
                return Some(parent.join("inspector"));
            }
            if let Some(data) = std::env::var_os("LARP_DATA_DIR")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
            {
                return Some(data.join("inspector"));
            }
            std::env::var_os("LOCALAPPDATA")
                .filter(|v| !v.is_empty())
                .map(|la| PathBuf::from(la).join("Luffy").join("inspector"))
        })
        .as_ref()
}

/// Zero-overhead runtime check: returns `false` via a single atomic load when inactive.
#[inline(always)]
pub fn enabled() -> bool {
    match STATE.load(Ordering::Relaxed) {
        2 => true,
        1 => false,
        _ => init_enabled(),
    }
}

#[cold]
#[inline(never)]
fn init_enabled() -> bool {
    let env_on = std::env::var("LARP_INSPECTOR")
        .is_ok_and(|v| !v.is_empty() && v != "0");
    let auto_on = env_on || crate::validator::enabled();
    let code = if auto_on { 2 } else { 1 };
    let _ = STATE.compare_exchange(0, code, Ordering::AcqRel, Ordering::Acquire);
    let active = STATE.load(Ordering::Acquire) == 2;
    if active {
        on_activate();
    }
    active
}

/// Enables or disables Luffy Inspector live. When enabled, boots the non-blocking worker thread.
pub fn set_enabled(on: bool) {
    STATE.store(if on { 2 } else { 1 }, Ordering::Release);
    if on {
        on_activate();
    }
}

fn on_activate() {
    if std::env::var("LARP_INSPECTOR_ANOMALIES").is_ok_and(|v| !v.is_empty() && v != "0") {
        capture::set_anomaly_probe(true);
    }
    if std::env::var("LARP_INSPECTOR_AUTO_CAPTURE").is_ok_and(|v| !v.is_empty() && v != "0") {
        AUTO_CAPTURE_ANOMALY.store(true, Ordering::Release);
    }
    if let Some(dir) = ensure_dir_configured() {
        let hotkeys_file = dir.join("hotkeys.json");
        if let Ok(txt) = std::fs::read_to_string(&hotkeys_file)
            && let Ok(mut g) = store().lock()
        {
            apply_hotkeys_json(&mut g.hotkeys, &txt);
        }
    }
    let _ = worker();
}

/// Whether Inspector requests per-pass GPU timestamp measurement (`cardzones`).
#[inline]
pub(crate) fn gpu_passes_enabled() -> bool {
    static GPU_PASSES: OnceLock<bool> = OnceLock::new();
    *GPU_PASSES.get_or_init(|| {
        enabled()
            && std::env::var("LARP_INSPECTOR_GPU_PASSES")
                .is_ok_and(|v| !v.is_empty() && v != "0")
    })
}

fn worker() -> Option<&'static SyncSender<WorkerMsg>> {
    WORKER_TX
        .get_or_init(|| {
            let dir = ensure_dir_configured()?;
            let _ = std::fs::create_dir_all(&dir);
            let (tx, rx) = mpsc::sync_channel::<WorkerMsg>(1024);
            let _ = std::thread::Builder::new()
                .name("luffy-inspector".to_owned())
                .spawn(move || inspector_worker(dir, rx));
            Some(tx)
        })
        .as_ref()
}

fn inspector_worker(dir: PathBuf, rx: mpsc::Receiver<WorkerMsg>) {
    let events_path = dir.join("inspector-events.jsonl");
    let command_path = dir.join("command.json");
    let mut events_file: Option<BufWriter<File>> = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&events_path)
        .ok()
        .map(|f| BufWriter::with_capacity(32 * 1024, f));

    fn handle_msg(msg: WorkerMsg, events_file: &mut Option<BufWriter<File>>) {
        match msg {
            WorkerMsg::EventLine(line) => {
                if let Some(w) = events_file.as_mut() {
                    let _ = w.write_all(line.as_bytes());
                    let _ = w.write_all(b"\n");
                }
            }
            WorkerMsg::LiveStatus { path, json } => {
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let tmp = path.with_extension("json.tmp");
                if std::fs::write(&tmp, json.as_bytes()).is_ok() {
                    let _ = std::fs::rename(&tmp, &path);
                }
            }
            WorkerMsg::WriteFile { path, contents } => {
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(path, contents.as_bytes());
            }
        }
    }

    loop {
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(msg) => {
                handle_msg(msg, &mut events_file);
                while let Ok(next) = rx.try_recv() {
                    handle_msg(next, &mut events_file);
                }
                if let Some(w) = events_file.as_mut() {
                    let _ = w.flush();
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if let Ok(cmd_txt) = std::fs::read_to_string(&command_path) {
            let _ = std::fs::remove_file(&command_path);
            execute_ipc_command(&cmd_txt);
        }
    }
    if let Some(w) = events_file.as_mut() {
        let _ = w.flush();
    }
}

fn send_worker(msg: WorkerMsg) {
    if let Some(tx) = worker() {
        let _ = tx.try_send(msg);
    }
}

fn emit_event_line(json: String) {
    if enabled() {
        send_worker(WorkerMsg::EventLine(json));
    }
}

pub fn set_gpu_info(name: &str, vendor_id: u32, device_id: u32, dedicated_vram_mb: u64, driver_version: &str) {
    let Ok(mut g) = store().lock() else { return };
    g.meta.adapter_name = name.to_owned();
    g.meta.vendor_id = vendor_id;
    g.meta.device_id = device_id;
    g.meta.dedicated_vram_mb = dedicated_vram_mb;
    g.meta.driver_version = driver_version.to_owned();
}

pub fn set_build_id(id: &str) {
    if id.is_empty() {
        return;
    }
    let Ok(mut g) = store().lock() else { return };
    g.meta.build_id = id.to_owned();
}

pub fn set_effective_settings(json_obj: &str) {
    let Ok(mut g) = store().lock() else { return };
    g.meta.effective_settings_json = json_obj.to_owned();
}

fn elapsed_since_start_ms() -> u64 {
    START_INSTANT
        .get_or_init(Instant::now)
        .elapsed()
        .as_millis() as u64
}

pub(crate) fn note_runtime_init() {
    let _ = START_INSTANT.get_or_init(Instant::now);
    let ms = elapsed_since_start_ms();
    if RUNTIME_INIT_MS.set(ms).is_ok() && enabled() {
        emit_event_line(format!(
            "{{\"ts_ms\":{},\"kind\":\"startup_milestone\",\"milestone\":\"runtime_init\",\"elapsed_ms\":{ms}}}",
            now_ms()
        ));
    }
}

pub(crate) fn note_first_frame() {
    if FIRST_FRAME_MS.get().is_some() {
        return;
    }
    let ms = elapsed_since_start_ms();
    if FIRST_FRAME_MS.set(ms).is_ok() && enabled() {
        emit_event_line(format!(
            "{{\"ts_ms\":{},\"kind\":\"startup_milestone\",\"milestone\":\"first_frame\",\"elapsed_ms\":{ms}}}",
            now_ms()
        ));
    }
}

pub(crate) fn note_playable_world() {
    if PLAYABLE_WORLD_MS.get().is_some() {
        return;
    }
    let ms = elapsed_since_start_ms();
    if PLAYABLE_WORLD_MS.set(ms).is_ok() && enabled() {
        let p7 = crate::pipeline::phase7_summary();
        emit_event_line(format!(
            "{{\"ts_ms\":{},\"kind\":\"startup_milestone\",\"milestone\":\"playable_world\",\"elapsed_ms\":{ms},\"runtime_init_ms\":{},\"first_frame_ms\":{},\"created_total\":{},\"unique_pipelines\":{},\"deduplicated\":{},\"required_queued\":{},\"speculative_queued\":{},\"cache_hit_rate_pct\":{:.2},\"worker_utilization_pct\":{:.2},\"first_use_stalls\":{},\"manifest_reason\":\"{}\"}}",
            now_ms(),
            RUNTIME_INIT_MS.get().copied().unwrap_or(0),
            FIRST_FRAME_MS.get().copied().unwrap_or(0),
            p7.created_total,
            p7.unique_pipelines,
            p7.deduplicated,
            p7.required_queued,
            p7.speculative_queued,
            p7.cache_hit_rate_pct,
            p7.worker_utilization_pct,
            p7.first_use_stalls,
            p7.manifest_reason,
        ));
    }
}

pub fn hotkey_config() -> HotkeyConfig {
    store().lock().map_or_else(|e| e.into_inner().hotkeys, |g| g.hotkeys)
}

pub fn set_hotkey_config(cfg: HotkeyConfig) {
    let Ok(mut g) = store().lock() else { return };
    g.hotkeys = cfg;
}

pub fn match_hotkey(vk: u8, ctrl: bool, shift: bool, alt: bool) -> Option<InspectorAction> {
    if !enabled() {
        return None;
    }
    store().lock().ok().and_then(|g| g.hotkeys.match_key(vk, ctrl, shift, alt))
}

pub fn trigger_hotkey_action(action: InspectorAction) {
    if !enabled() {
        return;
    }
    let frame = crate::queue::presented();
    record_input("hotkey", action.as_str().to_owned(), "developer_hotkey".to_owned());
    match action {
        InspectorAction::CaptureBug => {
            if let Some(dir) = trigger_bug_capture("hotkey_bug_capture") {
                tracing::info!(frame, dir = %dir.display(), "luffy-inspector: bug capture bundle saved");
            }
        }
        InspectorAction::ToggleRecording => {
            let active = toggle_recording("hotkey");
            tracing::info!(frame, recording = active, "luffy-inspector: performance recording toggled");
        }
        InspectorAction::MarkScene => {
            let scene = mark_scene(None, "hotkey");
            tracing::info!(frame, %scene, "luffy-inspector: marked gameplay scene");
        }
        InspectorAction::ExportBundle => {
            if let Some(dir) = trigger_bundle_export("hotkey_export_bundle") {
                tracing::info!(frame, dir = %dir.display(), "luffy-inspector: diagnostic bundle exported");
            }
        }
    }
}

pub fn recording_active() -> bool {
    RECORDING_ACTIVE.load(Ordering::Acquire)
}

pub fn toggle_recording(source: &str) -> bool {
    let next = !RECORDING_ACTIVE.fetch_xor(true, Ordering::AcqRel);
    emit_event_line(format!(
        "{{\"ts_ms\":{},\"kind\":\"recording_toggled\",\"active\":{next},\"source\":\"{}\"}}",
        now_ms(),
        json_escape(source),
    ));
    next
}

pub fn mark_scene(label: Option<&str>, source: &str) -> String {
    let resolved = match label.map(str::trim).filter(|s| !s.is_empty()) {
        Some(l) => l.to_owned(),
        None => {
            let n = SCENE_COUNTER.fetch_add(1, Ordering::Relaxed) + 1;
            format!("scene_{n:03}")
        }
    };
    if let Ok(mut g) = store().lock() {
        g.active_scene = resolved.clone();
    }
    emit_event_line(format!(
        "{{\"ts_ms\":{},\"kind\":\"scene_marker\",\"label\":\"{}\",\"source\":\"{}\",\"frame\":{}}}",
        now_ms(),
        json_escape(&resolved),
        json_escape(source),
        crate::queue::presented(),
    ));
    resolved
}

/// Pushes a sanitized non-text input event into the 30s ring buffer (no passwords/typed chars).
pub fn record_input(kind: &'static str, code: String, detail: String) {
    if !enabled() || !recording_active() {
        return;
    }
    let ts_ms = now_ms() as u64;
    let frame = crate::queue::presented();
    let Ok(mut g) = store().try_lock() else { return };
    push_bounded_input(&mut g.inputs, ts_ms, InputEventRecord {
        ts_ms,
        frame,
        kind,
        code,
        detail,
    });
}

fn push_bounded_input(buf: &mut VecDeque<InputEventRecord>, now: u64, rec: InputEventRecord) {
    buf.push_back(rec);
    let cutoff = now.saturating_sub(ROLLING_WINDOW_MS);
    while buf.front().is_some_and(|e| e.ts_ms < cutoff) || buf.len() > MAX_RING_ENTRIES {
        buf.pop_front();
    }
}

fn push_bounded_telemetry(buf: &mut VecDeque<TelemetrySample>, now: u64, sample: TelemetrySample) {
    buf.push_back(sample);
    let cutoff = now.saturating_sub(ROLLING_WINDOW_MS);
    while buf.front().is_some_and(|e| e.ts_ms < cutoff) || buf.len() > MAX_RING_ENTRIES {
        buf.pop_front();
    }
}

fn push_bounded_anomaly(buf: &mut VecDeque<InspectorAnomaly>, now: u64, item: InspectorAnomaly) {
    buf.push_back(item);
    let cutoff = now.saturating_sub(ROLLING_WINDOW_MS * 2);
    while buf.front().is_some_and(|e| e.ts_ms < cutoff) || buf.len() > 256 {
        buf.pop_front();
    }
}

pub(crate) fn update_gpu_passes(
    frames: f64,
    gfx_ms: f64,
    compute_ms: f64,
    rt_ms: f64,
    passes: &[(&str, &str, f64, f64, f64, bool)],
) {
    if !enabled() {
        return;
    }
    let ts_ms = now_ms() as u64;
    let summary = GpuPassSummary {
        ts_ms,
        frames,
        gfx_ms,
        compute_ms,
        rt_ms,
        passes: passes
            .iter()
            .map(|(n, q, avg, s, longest, is_rt)| GpuPassSnapshot {
                name: (*n).to_owned(),
                queue: (*q).to_owned(),
                avg_ms: *avg,
                stretches: *s,
                longest_ms: *longest,
                is_rt: *is_rt,
            })
            .collect(),
    };
    if let Ok(mut g) = store().lock() {
        g.passes = Some(summary);
    }
}

pub(crate) fn vision_sample(frame: u64) -> (Option<TelemetrySample>, Option<GpuPassSummary>) {
    let Ok(g) = store().try_lock() else { return (None, None) };
    let sample = g.telemetry.back().filter(|s| s.frame == frame).cloned();
    (sample, g.passes.clone())
}

/// Builds a live telemetry sample from runtime stats.
pub(crate) fn record_frame(
    dt_ms: f64,
    cpu_submit_ms: f64,
    gpu_wait_ms: f64,
    present_ms: f64,
    thin_wait_ms: f64,
    pso_wait_ms: f64,
    reflex_ms: f64,
    frame_wait_ms: f64,
    heapfeed_ms: f64,
    copies_ms: f64,
    draws: u64,
    fg_each: u32,
    state: &'static str,
    swapchain_size: [u32; 2],
) {
    let inspector = enabled();
    if !inspector && !capture::vision::active() {
        return;
    }
    let ts_ms = now_ms() as u64;
    let frame = crate::queue::presented();
    let rendered_fps = if dt_ms > 0.05 { 1000.0 / dt_ms } else { 0.0 };
    let fg_mult = fg_each.max(1);
    let displayed_fps = rendered_fps * f64::from(fg_mult);
    let fg_backend = crate::dlssfg::running()
        .map_or_else(|| if crate::xefg::presents() { "XeFG" } else { "Off" }, |g| g.name());

    let [made_pso, loaded_pso, making_pso, waiting_pso] = crate::pipeline::host_counts();
    let acct = crate::hostmem::now();
    let mb = |b: u64| b as f64 / (1024.0 * 1024.0);
    let copies_pool_mb = mb(acct.pools[crate::hostmem::Pool::Copies as usize][crate::hostmem::Place::Card as usize]);
    let streamed_pool_mb = mb(acct.pools[crate::hostmem::Pool::Streamed as usize][crate::hostmem::Place::Card as usize]);
    let textures_pool_mb = mb(acct.pools[crate::hostmem::Pool::Textures as usize][crate::hostmem::Place::Card as usize]);
    let rt_pool_mb = mb(acct.pools[crate::hostmem::Pool::RayTracing as usize][crate::hostmem::Place::Card as usize]);

    let figs = crate::cardmem::figures();
    let vram_used_mb = figs.map_or(0.0, |f| mb(f.used));
    let vram_budget_mb = figs.map_or(0.0, |f| mb(f.budget));
    let vram_target_mb = figs.map_or(0.0, |f| mb(f.target()));
    let ram_working_set_mb = mb(crate::host::private_resident());
    let ram_private_commit_mb = {
        #[cfg(feature = "diagnostics")]
        {
            mb(crate::host::private_bytes())
        }
        #[cfg(not(feature = "diagnostics"))]
        {
            ram_working_set_mb
        }
    };
    let pressure_level = crate::cardmem::pressure_level();
    let texture_drop = crate::cardmem::texture_drop();

    let output_res = swapchain_size;
    let upscaler = upscaler_name(crate::dlss::upscaler());
    let measured = measured_render_size(output_res, crate::dlss::dispatch_sizes());
    let internal_res = measured.unwrap_or_default();
    let rt_active = crate::rt::is_active();

    let recent_cap_anomalies = if capture::anomaly_probe_active() {
        capture::recent_anomalies()
    } else {
        Vec::new()
    };

    let Ok(mut g) = store().lock() else { return };
    let scene_marker = g.active_scene.clone();
    let sample = TelemetrySample {
        ts_ms,
        frame,
        rendered_fps,
        displayed_fps,
        dt_ms,
        fg_multiplier: fg_mult,
        fg_backend,
        cpu_submit_ms,
        gpu_wait_ms,
        present_ms,
        thin_wait_ms,
        pso_wait_ms,
        reflex_ms,
        frame_wait_ms,
        heapfeed_ms,
        copies_ms,
        draws,
        made_pso,
        loaded_pso,
        making_pso,
        waiting_pso,
        vram_used_mb,
        vram_budget_mb,
        vram_target_mb,
        copies_pool_mb,
        streamed_pool_mb,
        textures_pool_mb,
        rt_pool_mb,
        ram_working_set_mb,
        ram_private_commit_mb,
        pressure_level,
        texture_drop,
        internal_res,
        internal_res_known: measured.is_some(),
        output_res,
        upscaler,
        rt_active,
        state,
        scene_marker,
    };

    if !inspector {
        push_bounded_telemetry(&mut g.telemetry, ts_ms, sample);
        return;
    }
    let mut auto_capture_reason: Option<String> = None;
    evaluate_anomalies(&mut g, &sample, &recent_cap_anomalies, &mut auto_capture_reason);

    if recording_active() {
        push_bounded_telemetry(&mut g.telemetry, ts_ms, sample.clone());
    }

    let should_flush = g.last_live_flush.elapsed() >= Duration::from_millis(LIVE_STATUS_INTERVAL_MS);
    if should_flush {
        g.last_live_flush = Instant::now();
        if let Some(dir) = g.custom_dir.clone().or_else(|| inspector_dir().cloned()) {
            let live_json = build_live_status_json(&g, Some(&sample), &dir);
            send_worker(WorkerMsg::LiveStatus {
                path: dir.join("live-status.json"),
                json: live_json,
            });
        }
    }
    drop(g);

    if let Some(reason) = auto_capture_reason {
        let _ = trigger_bug_capture(&reason);
    }
}

fn evaluate_anomalies(
    g: &mut InspectorStore,
    s: &TelemetrySample,
    cap_anomalies: &[capture::AnomalyReport],
    auto_capture_reason: &mut Option<String>,
) {
    let gameplay_state = !matches!(s.state, "startup" | "pipeline_compilation" | "loading_screens" | "menus");
    let auto_cap = AUTO_CAPTURE_ANOMALY.load(Ordering::Acquire);

    // 1. Visual anomalies reported asynchronously by the swapchain anomaly probe.
    let mut newest_frame = g.last_capture_anomaly_frame;
    for r in cap_anomalies {
        if r.frame <= g.last_capture_anomaly_frame {
            continue;
        }
        newest_frame = newest_frame.max(r.frame);
        let kind_str = r.kind.label();
        emit_anomaly(
            &mut g.anomalies,
            s.ts_ms,
            r.frame,
            kind_str,
            "critical",
            r.detail.clone(),
        );
        if matches!(
            r.kind,
            capture::AnomalyKind::InvalidFloatOutput
                | capture::AnomalyKind::VerticalStriping
                | capture::AnomalyKind::HorizontalBanding
        ) {
            if let Some(prev) = g.last_mean_luma
                && (prev - r.mean_luma).abs() > 0.75
            {
                emit_anomaly(
                    &mut g.anomalies,
                    s.ts_ms,
                    r.frame,
                    "temporal_history_corruption",
                    "critical",
                    format!("luma jump {prev:.2} -> {:.2} alongside {kind_str}", r.mean_luma),
                );
            }
        }
        g.last_mean_luma = Some(r.mean_luma);
        if auto_cap && auto_capture_reason.is_none() {
            *auto_capture_reason = Some(format!("auto_anomaly:{kind_str}"));
        }
    }
    g.last_capture_anomaly_frame = newest_frame;

    // 2. Telemetry spikes, memory pressure, and unexpected PSO stalls.
    if gameplay_state && s.dt_ms >= 100.0 && s.ts_ms.saturating_sub(g.last_spike_ms) >= 2_000 {
        g.last_spike_ms = s.ts_ms;
        emit_anomaly(
            &mut g.anomalies,
            s.ts_ms,
            s.frame,
            "severe_frame_spike",
            "warning",
            format!(
                "dt={:.1}ms (gpu_wait={:.1}ms, thin_wait={:.1}ms, pso_wait={:.1}ms)",
                s.dt_ms, s.gpu_wait_ms, s.thin_wait_ms, s.pso_wait_ms
            ),
        );
    }

    let vram_over_budget = s.vram_budget_mb > 0.0 && s.vram_used_mb > s.vram_budget_mb;
    if (s.pressure_level >= 3 || vram_over_budget)
        && s.ts_ms.saturating_sub(g.last_pressure_ms) >= 5_000
    {
        g.last_pressure_ms = s.ts_ms;
        emit_anomaly(
            &mut g.anomalies,
            s.ts_ms,
            s.frame,
            "memory_pressure",
            "warning",
            format!(
                "pressure={}, vram={:.0}/{:.0}MB (copies={:.0}MB)",
                s.pressure_level, s.vram_used_mb, s.vram_budget_mb, s.copies_pool_mb
            ),
        );
    }

    if s.state != "startup" && s.pso_wait_ms >= 25.0 && s.ts_ms.saturating_sub(g.last_pso_stall_ms) >= 2_000 {
        g.last_pso_stall_ms = s.ts_ms;
        emit_anomaly(
            &mut g.anomalies,
            s.ts_ms,
            s.frame,
            "unexpected_pipeline_stall",
            "warning",
            format!("pso_wait={:.1}ms, making={}, waiting={}", s.pso_wait_ms, s.making_pso, s.waiting_pso),
        );
    }
}

fn emit_anomaly(
    buf: &mut VecDeque<InspectorAnomaly>,
    ts_ms: u64,
    frame: u64,
    kind: &'static str,
    severity: &'static str,
    detail: String,
) {
    emit_event_line(format!(
        "{{\"ts_ms\":{ts_ms},\"kind\":\"anomaly\",\"anomaly\":\"{kind}\",\"severity\":\"{severity}\",\"frame\":{frame},\"detail\":\"{}\"}}",
        json_escape(&detail),
    ));
    push_bounded_anomaly(buf, ts_ms, InspectorAnomaly {
        ts_ms,
        frame,
        kind,
        severity,
        detail,
        auto_captured_bundle: None,
    });
}

pub(crate) fn measured_render_size(output: [u32; 2], dispatch: Option<[u32; 4]>) -> Option<[u32; 2]> {
    let [rw, rh, ow, oh] = dispatch?;
    (output == [ow, oh]).then_some([rw, rh])
}

pub(crate) fn upscaler_name(id: u32) -> &'static str {
    match id {
        1 => "DLSS",
        2 => "FSR",
        3 => "XeSS",
        _ => "Original/OWN",
    }
}

/// Captures a complete bug-report bundle into `<inspector_dir>/bundles/bug-<ts_ms>/`
/// and arms next swapchain frame readback for `screenshot.png`.
pub fn trigger_bug_capture(reason: &str) -> Option<PathBuf> {
    write_bundle("bug", reason, true)
}

/// Exports a full diagnostic bundle into `<inspector_dir>/bundles/diag-<ts_ms>/`.
pub fn trigger_bundle_export(reason: &str) -> Option<PathBuf> {
    write_bundle("diag", reason, true)
}

fn write_bundle(prefix: &str, reason: &str, arm_screenshot: bool) -> Option<PathBuf> {
    let ts_ms = now_ms() as u64;
    let frame = crate::queue::presented();
    let dir_root = ensure_dir_configured()?;
    let bundle_dir = dir_root.join("bundles").join(format!("{prefix}-{ts_ms}"));
    let _ = std::fs::create_dir_all(&bundle_dir);

    let (metadata_json, telemetry_jsonl, inputs_json, render_state_json) = {
        let mut g = store().lock().unwrap_or_else(|e| e.into_inner());
        g.last_bundle_dir = Some(bundle_dir.clone());
        if arm_screenshot {
            g.pending_screenshot_dir = Some(bundle_dir.clone());
            SCREENSHOT_PENDING.store(true, Ordering::Release);
        }
        let meta = format_metadata_json(&g, ts_ms, frame, prefix, reason, &bundle_dir);
        let telem = format_telemetry_jsonl(&g.telemetry);
        let inputs = format_inputs_json(&g.inputs);
        let render = format_render_state_json(&g);
        (meta, telem, inputs, render)
    };

    let _ = std::fs::write(bundle_dir.join("metadata.json"), metadata_json.as_bytes());
    let _ = std::fs::write(bundle_dir.join("telemetry-30s.jsonl"), telemetry_jsonl.as_bytes());
    let _ = std::fs::write(bundle_dir.join("inputs-30s.json"), inputs_json.as_bytes());
    let _ = std::fs::write(bundle_dir.join("render-state.json"), render_state_json.as_bytes());
    if let Some(tail) = read_runtime_log_tail(&dir_root) {
        let _ = std::fs::write(bundle_dir.join("runtime-log-tail.txt"), tail.as_bytes());
    }

    emit_event_line(format!(
        "{{\"ts_ms\":{ts_ms},\"kind\":\"{prefix}_bundle\",\"frame\":{frame},\"reason\":\"{}\",\"path\":\"{}\"}}",
        json_escape(reason),
        json_escape(&bundle_dir.display().to_string()),
    ));
    Some(bundle_dir)
}

#[inline(always)]
pub(crate) fn screenshot_pending() -> bool {
    enabled() && SCREENSHOT_PENDING.load(Ordering::Acquire)
}

pub(crate) fn take_screenshot_target() -> Option<PathBuf> {
    if !SCREENSHOT_PENDING.swap(false, Ordering::AcqRel) {
        return None;
    }
    store().lock().ok().and_then(|mut g| g.pending_screenshot_dir.take())
}

pub(crate) fn save_screenshot_read_back(
    bundle_dir: &Path,
    buffer: &ID3D12Resource,
    footprint: &D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
) {
    let png_path = bundle_dir.join("screenshot.png");
    let ok = capture::write_png_from_read_back(png_path.clone(), true, buffer, footprint);
    if ok {
        send_worker(WorkerMsg::WriteFile {
            path: bundle_dir.join("screenshot-status.json"),
            contents: format!(
                "{{\"ts_ms\":{},\"width\":{},\"height\":{},\"dxgi_format\":{},\"path\":\"{}\"}}",
                now_ms(),
                footprint.Footprint.Width,
                footprint.Footprint.Height,
                footprint.Footprint.Format.0,
                json_escape(&png_path.display().to_string()),
            ),
        });
    }
}

fn read_runtime_log_tail(inspector_dir: &Path) -> Option<String> {
    let candidate = std::env::var_os("LARP_LOG_FILE")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .or_else(|| {
            let val_log = std::env::var_os("LARP_VALIDATOR_LOG")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)?;
            let parent = val_log.parent()?;
            let mut logs: Vec<PathBuf> = std::fs::read_dir(parent)
                .ok()?
                .filter_map(|e| e.ok().map(|x| x.path()))
                .filter(|p| p.extension().is_some_and(|e| e == "log"))
                .collect();
            logs.sort_by_key(|p| p.metadata().and_then(|m| m.modified()).ok());
            logs.pop()
        })
        .or_else(|| {
            let logs_dir = inspector_dir.parent()?.join("logs");
            let mut logs: Vec<PathBuf> = std::fs::read_dir(logs_dir)
                .ok()?
                .filter_map(|e| e.ok().map(|x| x.path()))
                .filter(|p| p.extension().is_some_and(|e| e == "log"))
                .collect();
            logs.sort_by_key(|p| p.metadata().and_then(|m| m.modified()).ok());
            logs.pop()
        })?;

    let mut file = File::open(candidate).ok()?;
    let len = file.metadata().ok()?.len();
    let max_bytes = 64 * 1024;
    if len > max_bytes {
        let _ = file.seek(SeekFrom::Start(len - max_bytes));
    }
    let mut text = String::new();
    let _ = file.read_to_string(&mut text);
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(250);
    Some(lines[start..].join("\n"))
}

fn format_telemetry_jsonl(buf: &VecDeque<TelemetrySample>) -> String {
    let mut out = String::with_capacity(buf.len() * 256);
    for s in buf {
        use std::fmt::Write as _;
        let _ = writeln!(out, "{}", format_sample_json(s));
    }
    out
}

fn format_sample_json(s: &TelemetrySample) -> String {
    format!(
        "{{\"ts_ms\":{},\"frame\":{},\"rendered_fps\":{:.2},\"displayed_fps\":{:.2},\"dt_ms\":{:.3},\
         \"fg_multiplier\":{},\"fg_backend\":\"{}\",\"cpu_submit_ms\":{:.3},\"gpu_wait_ms\":{:.3},\
         \"present_ms\":{:.3},\"thin_wait_ms\":{:.3},\"pso_wait_ms\":{:.3},\"reflex_ms\":{:.3},\
         \"frame_wait_ms\":{:.3},\"heapfeed_ms\":{:.3},\"copies_ms\":{:.3},\"draws\":{},\
         \"made_pso\":{},\"loaded_pso\":{},\"making_pso\":{},\"waiting_pso\":{},\
         \"vram_used_mb\":{:.1},\"vram_budget_mb\":{:.1},\"vram_target_mb\":{:.1},\
         \"copies_pool_mb\":{:.1},\"streamed_pool_mb\":{:.1},\"textures_pool_mb\":{:.1},\"rt_pool_mb\":{:.1},\
         \"ram_working_set_mb\":{:.1},\"ram_private_commit_mb\":{:.1},\"pressure_level\":{},\"texture_drop\":{},\
         \"internal_res\":[{},{}],\"internal_res_known\":{},\"output_res\":[{},{}],\"upscaler\":\"{}\",\"rt_active\":{},\
         \"state\":\"{}\",\"scene_marker\":\"{}\"}}",
        s.ts_ms, s.frame, s.rendered_fps, s.displayed_fps, s.dt_ms,
        s.fg_multiplier, json_escape(s.fg_backend), s.cpu_submit_ms, s.gpu_wait_ms,
        s.present_ms, s.thin_wait_ms, s.pso_wait_ms, s.reflex_ms,
        s.frame_wait_ms, s.heapfeed_ms, s.copies_ms, s.draws,
        s.made_pso, s.loaded_pso, s.making_pso, s.waiting_pso,
        s.vram_used_mb, s.vram_budget_mb, s.vram_target_mb,
        s.copies_pool_mb, s.streamed_pool_mb, s.textures_pool_mb, s.rt_pool_mb,
        s.ram_working_set_mb, s.ram_private_commit_mb, s.pressure_level, s.texture_drop,
        s.internal_res[0], s.internal_res[1], s.internal_res_known, s.output_res[0], s.output_res[1],
        json_escape(s.upscaler), s.rt_active,
        json_escape(s.state), json_escape(&s.scene_marker),
    )
}

fn format_inputs_json(buf: &VecDeque<InputEventRecord>) -> String {
    let mut out = String::from("[\n");
    for (i, ev) in buf.iter().enumerate() {
        use std::fmt::Write as _;
        if i > 0 {
            out.push_str(",\n");
        }
        let _ = write!(
            out,
            "  {{\"ts_ms\":{},\"frame\":{},\"kind\":\"{}\",\"code\":\"{}\",\"detail\":\"{}\"}}",
            ev.ts_ms,
            ev.frame,
            json_escape(ev.kind),
            json_escape(&ev.code),
            json_escape(&ev.detail),
        );
    }
    out.push_str("\n]");
    out
}

fn format_render_state_json(g: &InspectorStore) -> String {
    let passes = match &g.passes {
        Some(p) => {
            let list: Vec<String> = p
                .passes
                .iter()
                .map(|x| {
                    format!(
                        "{{\"name\":\"{}\",\"queue\":\"{}\",\"avg_ms\":{:.3},\"stretches\":{:.2},\"longest_ms\":{:.3},\"is_rt\":{}}}",
                        json_escape(&x.name),
                        json_escape(&x.queue),
                        x.avg_ms,
                        x.stretches,
                        x.longest_ms,
                        x.is_rt
                    )
                })
                .collect();
            format!(
                "{{\"ts_ms\":{},\"gfx_ms\":{:.3},\"compute_ms\":{:.3},\"rt_ms\":{:.3},\"passes\":[{}]}}",
                p.ts_ms, p.gfx_ms, p.compute_ms, p.rt_ms, list.join(",")
            )
        }
        None => "null".to_owned(),
    };
    let anomalies: Vec<String> = g
        .anomalies
        .iter()
        .map(|a| {
            format!(
                "{{\"ts_ms\":{},\"frame\":{},\"kind\":\"{}\",\"severity\":\"{}\",\"detail\":\"{}\"}}",
                a.ts_ms, a.frame, json_escape(a.kind), json_escape(a.severity), json_escape(&a.detail),
            )
        })
        .collect();
    let last_sample = g.telemetry.back().map_or_else(|| "null".to_owned(), format_sample_json);
    format!(
        "{{\n  \"ts_ms\": {},\n  \"last_sample\": {},\n  \"gpu_passes\": {},\n  \"anomalies\": [{}]\n}}",
        now_ms(),
        last_sample,
        passes,
        anomalies.join(","),
    )
}

fn format_metadata_json(
    g: &InspectorStore,
    ts_ms: u64,
    frame: u64,
    kind: &str,
    reason: &str,
    bundle_dir: &Path,
) -> String {
    format!(
        "{{\n  \"schema_version\": 1,\n  \"bundle_kind\": \"{}\",\n  \"ts_ms\": {},\n  \"frame\": {},\n  \"pid\": {},\n  \"reason\": \"{}\",\n  \"bundle_dir\": \"{}\",\n  \"build_id\": \"{}\",\n  \"scene_marker\": \"{}\",\n  \"recording_active\": {},\n  \"anomaly_probe_active\": {},\n  \"gpu\": {{\n    \"name\": \"{}\",\n    \"vendor_id\": \"0x{:04x}\",\n    \"device_id\": \"0x{:04x}\",\n    \"dedicated_vram_mb\": {},\n    \"driver_version\": \"{}\"\n  }},\n  \"hotkeys\": {{\n    \"bug_capture\": \"{}\",\n    \"toggle_recording\": \"{}\",\n    \"mark_scene\": \"{}\",\n    \"export_bundle\": \"{}\"\n  }},\n  \"effective_settings\": {}\n}}",
        json_escape(kind),
        ts_ms,
        frame,
        std::process::id(),
        json_escape(reason),
        json_escape(&bundle_dir.display().to_string()),
        json_escape(&g.meta.build_id),
        json_escape(&g.active_scene),
        recording_active(),
        capture::anomaly_probe_active(),
        json_escape(&g.meta.adapter_name),
        g.meta.vendor_id,
        g.meta.device_id,
        g.meta.dedicated_vram_mb,
        json_escape(&g.meta.driver_version),
        json_escape(&g.hotkeys.bug_capture.format_label()),
        json_escape(&g.hotkeys.toggle_recording.format_label()),
        json_escape(&g.hotkeys.mark_scene.format_label()),
        json_escape(&g.hotkeys.export_bundle.format_label()),
        g.meta.effective_settings_json,
    )
}

fn build_live_status_json(g: &InspectorStore, sample: Option<&TelemetrySample>, dir: &Path) -> String {
    let sample_json = sample
        .or_else(|| g.telemetry.back())
        .map_or_else(|| "null".to_owned(), format_sample_json);
    let anomalies: Vec<String> = g
        .anomalies
        .iter()
        .rev()
        .take(12)
        .map(|a| {
            format!(
                "{{\"ts_ms\":{},\"frame\":{},\"kind\":\"{}\",\"severity\":\"{}\",\"detail\":\"{}\"}}",
                a.ts_ms, a.frame, json_escape(a.kind), json_escape(a.severity), json_escape(&a.detail)
            )
        })
        .collect();
    let passes = match &g.passes {
        Some(p) => {
            let items: Vec<String> = p
                .passes
                .iter()
                .take(12)
                .map(|x| {
                    format!(
                        "{{\"name\":\"{}\",\"queue\":\"{}\",\"avg_ms\":{:.3},\"is_rt\":{}}}",
                        json_escape(&x.name),
                        json_escape(&x.queue),
                        x.avg_ms,
                        x.is_rt
                    )
                })
                .collect();
            format!(
                "{{\"gfx_ms\":{:.3},\"compute_ms\":{:.3},\"rt_ms\":{:.3},\"passes\":[{}]}}",
                p.gfx_ms, p.compute_ms, p.rt_ms, items.join(",")
            )
        }
        None => "null".to_owned(),
    };
    let last_bundle = g
        .last_bundle_dir
        .as_ref()
        .map_or_else(|| "null".to_owned(), |p| format!("\"{}\"", json_escape(&p.display().to_string())));
    let p7 = crate::pipeline::phase7_summary();
    let opt_ms = |o: Option<&u64>| o.map_or_else(|| "null".to_owned(), u64::to_string);

    format!(
        "{{\"ts_ms\":{},\"pid\":{},\"recording_active\":{},\"anomaly_probe_active\":{},\"auto_capture\":{},\
         \"inspector_dir\":\"{}\",\"scene_marker\":\"{}\",\"ring_samples\":{},\"ring_inputs\":{},\
         \"last_bundle\":{},\"build_id\":\"{}\",\"gpu\":{{\"name\":\"{}\",\"vram_mb\":{},\"driver\":\"{}\"}},\
         \"startup\":{{\"runtime_init_ms\":{},\"first_frame_ms\":{},\"playable_world_ms\":{}}},\
         \"pipeline_summary\":{{\"created_total\":{},\"unique_pipelines\":{},\"deduplicated\":{},\"required_queued\":{},\"speculative_queued\":{},\"cache_made\":{},\"cache_loaded\":{},\"manifest_skipped\":{},\"manifest_reason\":\"{}\",\"cache_absent\":{},\"cache_damaged\":{},\"cache_refused\":{},\"cache_hit_rate_pct\":{:.2},\"first_use_stalls\":{},\"workers_total\":{},\"workers_busy\":{},\"worker_utilization_pct\":{:.1}}},\
         \"hotkeys\":{{\"bug_capture\":\"{}\",\"toggle_recording\":\"{}\",\"mark_scene\":\"{}\",\"export_bundle\":\"{}\"}},\
         \"sample\":{},\"gpu_passes\":{},\"recent_anomalies\":[{}]}}",
        now_ms(),
        std::process::id(),
        recording_active(),
        capture::anomaly_probe_active(),
        AUTO_CAPTURE_ANOMALY.load(Ordering::Acquire),
        json_escape(&dir.display().to_string()),
        json_escape(&g.active_scene),
        g.telemetry.len(),
        g.inputs.len(),
        last_bundle,
        json_escape(&g.meta.build_id),
        json_escape(&g.meta.adapter_name),
        g.meta.dedicated_vram_mb,
        json_escape(&g.meta.driver_version),
        opt_ms(RUNTIME_INIT_MS.get()),
        opt_ms(FIRST_FRAME_MS.get()),
        opt_ms(PLAYABLE_WORLD_MS.get()),
        p7.created_total,
        p7.unique_pipelines,
        p7.deduplicated,
        p7.required_queued,
        p7.speculative_queued,
        p7.cache_made,
        p7.cache_loaded,
        p7.manifest_skipped,
        json_escape(p7.manifest_reason),
        p7.cache_absent,
        p7.cache_damaged,
        p7.cache_refused,
        p7.cache_hit_rate_pct,
        p7.first_use_stalls,
        p7.workers_total,
        p7.workers_busy,
        p7.worker_utilization_pct,
        json_escape(&g.hotkeys.bug_capture.format_label()),
        json_escape(&g.hotkeys.toggle_recording.format_label()),
        json_escape(&g.hotkeys.mark_scene.format_label()),
        json_escape(&g.hotkeys.export_bundle.format_label()),
        sample_json,
        passes,
        anomalies.join(","),
    )
}

fn parse_simple_json_kv(txt: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let trimmed = txt.trim().trim_start_matches('{').trim_end_matches('}');
    for entry in trimmed.split(',') {
        let Some((k, v)) = entry.split_once(':') else { continue };
        let key = k.trim().trim_matches('"').to_ascii_lowercase();
        let val = v.trim().trim_matches('"').to_owned();
        if !key.is_empty() {
            map.insert(key, val);
        }
    }
    map
}

fn apply_hotkeys_json(cfg: &mut HotkeyConfig, txt: &str) {
    let kv = parse_simple_json_kv(txt);
    if let Some(s) = kv.get("bug_capture").and_then(|v| HotkeyBinding::parse(v)) {
        cfg.bug_capture = s;
    }
    if let Some(s) = kv.get("toggle_recording").and_then(|v| HotkeyBinding::parse(v)) {
        cfg.toggle_recording = s;
    }
    if let Some(s) = kv.get("mark_scene").and_then(|v| HotkeyBinding::parse(v)) {
        cfg.mark_scene = s;
    }
    if let Some(s) = kv.get("export_bundle").and_then(|v| HotkeyBinding::parse(v)) {
        cfg.export_bundle = s;
    }
}

fn execute_ipc_command(txt: &str) {
    let kv = parse_simple_json_kv(txt);
    let action = kv.get("action").map(|s| s.to_ascii_lowercase()).unwrap_or_default();
    let reason = kv.get("reason").cloned().unwrap_or_else(|| "launcher_ipc".to_owned());
    match action.as_str() {
        "capture_bug" => {
            let _ = trigger_bug_capture(&reason);
        }
        "toggle_recording" => {
            let src = kv.get("source").map_or("launcher_ipc", String::as_str);
            let _ = toggle_recording(src);
        }
        "mark_scene" => {
            let label = kv.get("label").map(String::as_str);
            let src = kv.get("source").map_or("launcher_ipc", String::as_str);
            let _ = mark_scene(label, src);
        }
        "export_bundle" => {
            let _ = trigger_bundle_export(&reason);
        }
        "set_anomaly_probe" => {
            let on = kv.get("enabled").is_some_and(|v| v == "true" || v == "1");
            capture::set_anomaly_probe(on);
        }
        "set_auto_capture" => {
            let on = kv.get("enabled").is_some_and(|v| v == "true" || v == "1");
            AUTO_CAPTURE_ANOMALY.store(on, Ordering::Release);
        }
        "set_hotkeys" => {
            if let Ok(mut g) = store().lock() {
                apply_hotkeys_json(&mut g.hotkeys, txt);
                if let Some(spec) = kv.get("spec").or_else(|| kv.get("reason"))
                    && !spec.is_empty()
                {
                    g.hotkeys.apply_spec(spec);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn internal_size_requires_a_matching_dispatch() {
        let observed = Some([1280, 720, 1920, 1080]);
        assert_eq!(measured_render_size([1920, 1080], observed), Some([1280, 720]));
        assert_eq!(measured_render_size([1600, 900], observed), None);
        assert_eq!(measured_render_size([1920, 1080], None), None);
    }

    fn sample_at(ts_ms: u64, dt_ms: f64, pso_wait_ms: f64, pressure_level: u32) -> TelemetrySample {
        TelemetrySample {
            ts_ms,
            frame: ts_ms / 33,
            rendered_fps: 1000.0 / dt_ms.max(0.1),
            displayed_fps: 1000.0 / dt_ms.max(0.1),
            dt_ms,
            fg_multiplier: 1,
            fg_backend: "Off",
            cpu_submit_ms: 4.0,
            gpu_wait_ms: 8.0,
            present_ms: 0.5,
            thin_wait_ms: 1.0,
            pso_wait_ms,
            reflex_ms: 0.5,
            frame_wait_ms: 0.0,
            heapfeed_ms: 0.1,
            copies_ms: 0.2,
            draws: 4200,
            made_pso: 120,
            loaded_pso: 17000,
            making_pso: 0,
            waiting_pso: 0,
            vram_used_mb: 6100.0,
            vram_budget_mb: 7200.0,
            vram_target_mb: 6900.0,
            copies_pool_mb: 420.0,
            streamed_pool_mb: 2800.0,
            textures_pool_mb: 1100.0,
            rt_pool_mb: 240.0,
            ram_working_set_mb: 5800.0,
            ram_private_commit_mb: 6200.0,
            pressure_level,
            texture_drop: 0,
            internal_res: [1920, 1200],
            internal_res_known: true,
            output_res: [2560, 1600],
            upscaler: "Original/OWN",
            rt_active: true,
            state: "world_gameplay",
            scene_marker: "downtown".to_owned(),
        }
    }

    #[test]
    fn hotkey_defaults_avoid_bare_f_key_collisions() {
        let cfg = HotkeyConfig::default();
        // Bare F8/F9/F10/F11 must NOT trigger default Inspector actions (no collision with runtime hooks).
        assert_eq!(cfg.match_key(0x77, false, false, false), None);
        assert_eq!(cfg.match_key(0x78, false, false, false), None);
        assert_eq!(cfg.match_key(0x79, false, false, false), None);
        assert_eq!(cfg.match_key(0x7A, false, false, false), None);
        // Ctrl+Shift+F8..F11 map cleanly.
        assert_eq!(cfg.match_key(0x77, true, true, false), Some(InspectorAction::CaptureBug));
        assert_eq!(cfg.match_key(0x78, true, true, false), Some(InspectorAction::ToggleRecording));
        assert_eq!(cfg.match_key(0x79, true, true, false), Some(InspectorAction::MarkScene));
        assert_eq!(cfg.match_key(0x7A, true, true, false), Some(InspectorAction::ExportBundle));
    }

    #[test]
    fn hotkey_spec_parser_supports_custom_and_bare_profiles() {
        let mut cfg = HotkeyConfig::default();
        cfg.apply_spec("bug=Alt+F8,bundle=Ctrl+F12");
        assert_eq!(cfg.match_key(0x77, false, false, true), Some(InspectorAction::CaptureBug));
        assert_eq!(cfg.match_key(0x7B, true, false, false), Some(InspectorAction::ExportBundle));

        cfg.apply_spec("bare");
        assert_eq!(cfg.match_key(0x77, false, false, false), Some(InspectorAction::CaptureBug));
        assert_eq!(cfg.match_key(0x7A, false, false, false), Some(InspectorAction::ExportBundle));
    }

    #[test]
    fn ring_buffer_prunes_older_than_30_seconds() {
        let mut buf = VecDeque::new();
        for t in [1_000u64, 15_000, 30_500, 46_000] {
            push_bounded_telemetry(&mut buf, t, sample_at(t, 33.3, 0.0, 0));
        }
        // Cutoff at 46_000 - 30_000 = 16_000 -> 1_000 and 15_000 pruned.
        assert_eq!(buf.len(), 2);
        assert_eq!(buf.front().unwrap().ts_ms, 30_500);
        assert_eq!(buf.back().unwrap().ts_ms, 46_000);
    }

    #[test]
    fn anomaly_evaluator_flags_spike_pressure_and_pso_stall() {
        let mut s = InspectorStore::new();
        let mut auto_cap = None;
        let sample = sample_at(10_000, 145.0, 32.0, 3);
        evaluate_anomalies(&mut s, &sample, &[], &mut auto_cap);
        let kinds: Vec<&str> = s.anomalies.iter().map(|a| a.kind).collect();
        assert!(kinds.contains(&"severe_frame_spike"));
        assert!(kinds.contains(&"memory_pressure"));
        assert!(kinds.contains(&"unexpected_pipeline_stall"));
    }

    #[test]
    fn bundle_writer_produces_complete_sanitized_bundle() {
        let tmp = std::env::temp_dir().join(format!("luffy-inspector-test-{}", now_ms()));
        let _ = std::fs::create_dir_all(&tmp);
        {
            let mut g = store().lock().unwrap();
            g.custom_dir = Some(tmp.clone());
            push_bounded_telemetry(&mut g.telemetry, 50_000, sample_at(50_000, 33.0, 0.0, 0));
            push_bounded_input(&mut g.inputs, 50_000, InputEventRecord {
                ts_ms: 50_000,
                frame: 1500,
                kind: "gamepad",
                code: "PAD_RT".to_owned(),
                detail: "trigger".to_owned(),
            });
        }
        let prev = STATE.swap(2, Ordering::AcqRel);
        let dir = trigger_bug_capture("unit_test_bug").expect("bundle created");
        STATE.store(prev, Ordering::Release);

        assert!(dir.join("metadata.json").is_file());
        assert!(dir.join("telemetry-30s.jsonl").is_file());
        assert!(dir.join("inputs-30s.json").is_file());
        assert!(dir.join("render-state.json").is_file());
        let meta_txt = std::fs::read_to_string(dir.join("metadata.json")).unwrap();
        assert!(meta_txt.contains("\"bundle_kind\": \"bug\""));
        assert!(meta_txt.contains("unit_test_bug"));
        assert!(take_screenshot_target().is_some());

        if let Ok(mut g) = store().lock() {
            g.custom_dir = None;
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
