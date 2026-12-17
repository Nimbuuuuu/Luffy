use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};

const PRESENTMON_URL: &str =
    "https://github.com/GameTechDev/PresentMon/releases/download/v2.6.1/PresentMon-2.6.1-x64.exe";
const PRESENTMON_SHA256: &str =
    "809c339627136cb618b1c702a330045614d90bed42a9a4c74f0d817d8142845a";

#[derive(Default, Clone)]
pub struct ValidatorRunner {
    child: Arc<Mutex<Option<Child>>>,
    capture: Arc<Mutex<Option<Arc<CaptureState>>>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureMarker {
    pub ts_ms: u64,
    pub elapsed_sec: u64,
    pub state: String,
    pub source: String,
}

pub struct CaptureState {
    pub capture_dir: PathBuf,
    pub presentmon_exe: Option<PathBuf>,
    pub presentmon_csv: PathBuf,
    pub validator_jsonl: PathBuf,
    pub markers_json: PathBuf,
    pub elevated_presentmon: bool,
    pub instrumented: bool,
    pub warning: Option<String>,
    pub armed_waiting: AtomicBool,
    pub pmon_child: Mutex<Option<Child>>,
    pub markers: Mutex<Vec<CaptureMarker>>,
    pub stop_signal: AtomicBool,
    pub guided_benchmark: bool,
    pub guided_scene: String,
    pub duration_secs: u64,
    pub start_epoch_ms: Mutex<u64>,
    pub config: crate::config::Config,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureStatusEvent {
    pub capturing: bool,
    pub guided: bool,
    pub armed_waiting: bool,
    pub instrumented: bool,
    pub phase: String,
    pub remaining_secs: u64,
    pub elapsed_secs: u64,
    pub presentmon_active: bool,
    pub capture_dir: String,
    pub jsonl_path: String,
    pub csv_path: String,
    pub warning: Option<String>,
    pub message: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureStartRequest {
    pub guided_benchmark: bool,
    pub guided_scene: String, // "all_120s" | "walking" | "driving" | "combat" | "dense_world"
    pub duration_secs: Option<u64>,
    pub elevate_presentmon: bool,
    pub target_pid: Option<u32>,
    pub bench_resolution: Option<String>,
    pub bench_rt: Option<String>,
    pub bench_reconstruction: Option<String>, // "native" | "title_taau" | "dlss_quality" | "dlss_balanced" | "dlss_performance"
    pub config: crate::config::Config,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidatorStatus {
    pub active: bool,
    pub message: String,
    pub report_json: Option<String>,
    pub report_path: Option<String>,
    pub failed: boolean_compat!(),
}

// Keep exact boolean type without lints
macro_rules! boolean_compat {
    () => { bool };
}
pub(crate) use boolean_compat;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidatorRunRequest {
    pub mode: String,
    pub debug_layer: bool,
    pub bench_pipelines: bool,
    pub include_matrix: bool,
    pub cache_dir: Option<String>,
    pub game_dir: Option<String>,
    pub runtime_exe: Option<String>,
    pub log_path: Option<String>,
    pub validator_log_path: Option<String>,
    pub presentmon_csv: Option<String>,
    pub markers_path: Option<String>,
    pub auto_discover: bool,
    pub reference_profile: Option<String>,
    pub ref_image: Option<String>,
    pub capture_image: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportEntry {
    pub name: String,
    pub path: String,
    pub kind: String,
    pub size_bytes: u64,
    pub modified_epoch: u64,
}

pub fn reports_dir(base: &Path) -> PathBuf {
    base.join("validator-reports")
}

fn epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

pub fn find_validator_exe(base: &Path, larp_exe: &Path) -> Result<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(cur) = std::env::current_exe()
        && let Some(dir) = cur.parent()
    {
        candidates.push(dir.join("luffy-validator.exe"));
    }
    candidates.push(base.join("luffy-validator.exe"));
    if let Some(dir) = larp_exe.parent() {
        candidates.push(dir.join("luffy-validator.exe"));
    }
    for rel in [
        "target/release/luffy-validator.exe",
        "target/debug/luffy-validator.exe",
        "../target/release/luffy-validator.exe",
        "../target/debug/luffy-validator.exe",
        "../../target/release/luffy-validator.exe",
        "../../target/debug/luffy-validator.exe",
        "dist/Luffy-win64/luffy-validator.exe",
    ] {
        candidates.push(PathBuf::from(rel));
    }
    candidates
        .into_iter()
        .find(|p| p.is_file())
        .context("Could not find luffy-validator.exe beside Luffy.Launcher.exe or in target/")
}

pub fn auto_discover(
    base: &Path,
    config: &crate::config::Config,
    process_runner: &crate::process::Runner,
) -> Result<serde_json::Value> {
    let exe = find_validator_exe(base, &config.paths.larp_exe)?;
    let mut cmd = crate::process::command(exe);
    cmd.arg("discover").arg("--json");
    if !config.paths.cache_dir.as_os_str().is_empty() {
        cmd.arg("--cache-dir").arg(&config.paths.cache_dir);
    }
    if !config.paths.game_dir.as_os_str().is_empty() {
        cmd.arg("--game-dir").arg(&config.paths.game_dir);
    }
    if !config.paths.larp_exe.as_os_str().is_empty() {
        cmd.arg("--runtime-exe").arg(&config.paths.larp_exe);
    }
    let out = cmd.output().context("Running luffy-validator discover")?;
    ensure!(
        out.status.success(),
        "discover failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut val: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    let (runner_pid, runner_inst, runner_jsonl) = process_runner.active_instrumentation();
    let disc_pid = val.get("activePid").and_then(|v| v.as_u64()).map(|n| n as u32);
    let effective_pid = disc_pid.or(runner_pid);
    let is_instrumented = effective_pid.is_some() && runner_pid == effective_pid && runner_inst;
    if let Some(obj) = val.as_object_mut() {
        if let Some(p) = effective_pid {
            obj.insert("activePid".into(), serde_json::json!(p));
            if obj.get("activeProcessName").is_none_or(|v| v.is_null()) {
                obj.insert("activeProcessName".into(), serde_json::json!("Luffy.exe"));
            }
        }
        obj.insert("activeInstrumented".into(), serde_json::json!(is_instrumented));
        if is_instrumented && let Some(jp) = runner_jsonl {
            obj.insert("validatorJsonl".into(), serde_json::json!(jp.display().to_string()));
        }
    }
    Ok(val)
}

pub fn install_presentmon(base: &Path, larp_exe: &Path) -> Result<PathBuf> {
    let dst_dir = if let Some(dir) = larp_exe.parent().filter(|p| p.is_dir()) {
        dir.to_path_buf()
    } else if let Ok(cur) = std::env::current_exe()
        && let Some(dir) = cur.parent()
    {
        dir.to_path_buf()
    } else {
        base.join("tools")
    };
    fs::create_dir_all(&dst_dir)?;
    let dst = dst_dir.join("PresentMon-2.6.1-x64.exe");

    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(60))
        .user_agent("Luffy-Validator/0.7")
        .build()?;
    let bytes = client
        .get(PRESENTMON_URL)
        .send()
        .context("Downloading official PresentMon 2.6.1 release")?
        .error_for_status()
        .context("HTTP error downloading PresentMon 2.6.1")?
        .bytes()?;

    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let hex = format!("{:x}", hasher.finalize());
    ensure!(
        hex == PRESENTMON_SHA256,
        "SHA-256 verification failed for PresentMon-2.6.1-x64.exe (got {hex}, expected {PRESENTMON_SHA256})"
    );
    fs::write(&dst, &bytes)?;
    Ok(dst)
}

pub fn load_profiles(
    base: &Path,
    larp_exe: &Path,
    reference_profile: Option<&str>,
) -> Result<serde_json::Value> {
    let exe = find_validator_exe(base, larp_exe)?;
    let mut cmd = crate::process::command(exe);
    cmd.arg("profiles").arg("--json");
    if let Some(p) = reference_profile.filter(|s| !s.trim().is_empty()) {
        cmd.arg("--reference-profile").arg(p);
    }
    let out = cmd.output().context("Running luffy-validator profiles")?;
    ensure!(
        out.status.success(),
        "luffy-validator profiles failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(serde_json::from_slice(&out.stdout)?)
}

pub fn generate_template(
    base: &Path,
    larp_exe: &Path,
    kind: &str,
    destination: &Path,
) -> Result<()> {
    let exe = find_validator_exe(base, larp_exe)?;
    let cli_kind = match kind {
        "console-x" | "series-x" => "console-x",
        "image-meta" => "image-meta",
        _ => "console-s",
    };
    let out = crate::process::command(exe)
        .arg("template")
        .arg(cli_kind)
        .arg("--out")
        .arg(destination)
        .output()
        .context("Running luffy-validator template")?;
    ensure!(
        out.status.success(),
        "template failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(())
}

/// Runs `luffy-validator.exe` cleanly WITHOUT stdout/stderr pipe deadlocks:
/// spawns dedicated reader threads immediately after `spawn()` before waiting.
pub fn start_validation(
    app: AppHandle,
    runner: ValidatorRunner,
    base: PathBuf,
    larp_exe: PathBuf,
    req: ValidatorRunRequest,
) -> Result<()> {
    let exe = find_validator_exe(&base, &larp_exe)?;
    let out_dir = reports_dir(&base);
    fs::create_dir_all(&out_dir)?;

    {
        let guard = runner.child.lock().unwrap();
        ensure!(guard.is_none(), "Validator run is already active");
    }

    let mut cmd = crate::process::command(&exe);
    cmd.arg("run")
        .arg("--mode")
        .arg(match req.mode.as_str() {
            "live" => "live",
            "reference" => "reference",
            _ => "standalone",
        })
        .arg("--out-dir")
        .arg(&out_dir)
        .arg("--json")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    if req.debug_layer {
        cmd.arg("--debug-layer");
    }
    if req.bench_pipelines {
        cmd.arg("--bench-pipelines");
    }
    if req.include_matrix {
        cmd.arg("--matrix");
    }
    if req.auto_discover {
        cmd.arg("--auto-discover");
    }
    for (flag, val) in [
        ("--cache-dir", &req.cache_dir),
        ("--game-dir", &req.game_dir),
        ("--runtime-exe", &req.runtime_exe),
        ("--log", &req.log_path),
        ("--validator-log", &req.validator_log_path),
        ("--presentmon-csv", &req.presentmon_csv),
        ("--markers", &req.markers_path),
        ("--reference-profile", &req.reference_profile),
        ("--ref-image", &req.ref_image),
        ("--capture-image", &req.capture_image),
    ] {
        if let Some(v) = val.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
            cmd.arg(flag).arg(v);
        }
    }

    let mut child = cmd.spawn().context("Spawning luffy-validator.exe")?;
    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();
    let stdout_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut s) = stdout_pipe {
            let _ = s.read_to_end(&mut buf);
        }
        buf
    });
    let stderr_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut s) = stderr_pipe {
            let _ = s.read_to_end(&mut buf);
        }
        buf
    });

    {
        *runner.child.lock().unwrap() = Some(child);
    }

    let _ = app.emit(
        "validator-status",
        ValidatorStatus {
            active: true,
            message: "Running Luffy Validator…".into(),
            report_json: None,
            report_path: None,
            failed: false,
        },
    );

    std::thread::spawn(move || {
        let exit_status = loop {
            let res = {
                let mut guard = runner.child.lock().unwrap();
                match guard.as_mut() {
                    Some(ch) => match ch.try_wait() {
                        Ok(Some(status)) => {
                            *guard = None;
                            Some(Ok(status))
                        }
                        Ok(None) => None,
                        Err(e) => {
                            *guard = None;
                            Some(Err(e))
                        }
                    },
                    None => break None,
                }
            };
            if let Some(r) = res {
                break r.ok();
            }
            std::thread::sleep(Duration::from_millis(50));
        };

        let out_bytes = stdout_thread.join().unwrap_or_default();
        let err_bytes = stderr_thread.join().unwrap_or_default();
        let txt = String::from_utf8_lossy(&out_bytes).into_owned();
        let err = String::from_utf8_lossy(&err_bytes).into_owned();

        let status_msg = match exit_status {
            Some(status) => {
                let parsed_ok =
                    status.success() && serde_json::from_str::<serde_json::Value>(&txt).is_ok();
                let newest = list_reports(&base)
                    .into_iter()
                    .find(|r| r.kind == "json")
                    .map(|r| r.path);
                if parsed_ok {
                    ValidatorStatus {
                        active: false,
                        message: "Validator run completed cleanly.".into(),
                        report_json: Some(txt),
                        report_path: newest,
                        failed: false,
                    }
                } else if serde_json::from_str::<serde_json::Value>(&txt).is_ok() {
                    ValidatorStatus {
                        active: false,
                        message: if err.trim().is_empty() {
                            "Validator completed with failed assertions.".into()
                        } else {
                            err.trim().to_owned()
                        },
                        report_json: Some(txt),
                        report_path: newest,
                        failed: true,
                    }
                } else {
                    ValidatorStatus {
                        active: false,
                        message: if err.trim().is_empty() {
                            format!("Validator exited unexpectedly ({status}).")
                        } else {
                            err.trim().to_owned()
                        },
                        report_json: None,
                        report_path: None,
                        failed: true,
                    }
                }
            }
            None => ValidatorStatus {
                active: false,
                message: "Validator run stopped.".into(),
                report_json: None,
                report_path: None,
                failed: false,
            },
        };
        let _ = app.emit("validator-status", status_msg);
    });

    Ok(())
}

pub fn stop_validation(runner: &ValidatorRunner) -> Result<()> {
    let mut guard = runner.child.lock().unwrap();
    if let Some(mut ch) = guard.take() {
        let _ = ch.kill();
        let _ = ch.wait();
    }
    if let Some(cap) = runner.capture.lock().unwrap().take() {
        cap.stop_signal.store(true, Ordering::Release);
        terminate_presentmon(&cap);
    }
    Ok(())
}

pub fn start_capture(
    app: AppHandle,
    runner: ValidatorRunner,
    process_runner: crate::process::Runner,
    base: PathBuf,
    req: CaptureStartRequest,
) -> Result<()> {
    {
        let g = runner.capture.lock().unwrap();
        ensure!(g.is_none(), "A live gameplay capture session is already active");
    }

    let disc = auto_discover(&base, &req.config, &process_runner)?;
    let pmon_path = disc
        .get("presentmonExe")
        .and_then(|v| v.as_str())
        .map(PathBuf::from)
        .filter(|p| p.is_file());
    let (runner_pid, runner_inst, _) = process_runner.active_instrumentation();
    let active_pid = req
        .target_pid
        .or(runner_pid)
        .or_else(|| disc.get("activePid").and_then(|v| v.as_u64()).map(|n| n as u32));
    let can_direct = disc
        .get("presentmonCanRunDirect")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let already_running_uninstrumented =
        active_pid.is_some_and(|p| !(runner_pid == Some(p) && runner_inst));
    let instrumented = !already_running_uninstrumented;
    let capture_warning = if already_running_uninstrumented {
        Some(format!(
            "Target runtime (PID {}) is already running WITHOUT validator telemetry (LARP_VALIDATOR_LOG). GPU pass timings (DXR/raster), PSO stalls & CardMem events will be missing. Close the runtime, click Guided Benchmark / Auto Capture FIRST, then click Play.",
            active_pid.unwrap()
        ))
    } else {
        None
    };

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let capture_dir = reports_dir(&base).join(format!("capture-{ts}"));
    fs::create_dir_all(&capture_dir)?;
    let csv_path = capture_dir.join("presentmon.csv");
    let jsonl_path = capture_dir.join("validator-telemetry.jsonl");
    let markers_path = capture_dir.join("markers.json");

    // Wire zero-overhead telemetry + isolated benchmark overrides (without overwriting saved gameplay config!)
    let mut extra_env = Vec::new();
    if let Some(res) = req.bench_resolution.as_deref().filter(|s| !s.is_empty()) {
        extra_env.push(("LARP_RESOLUTION".into(), res.to_owned()));
    }
    if let Some(rt) = req.bench_rt.as_deref().filter(|s| !s.is_empty()) {
        extra_env.push(("LARP_RT".into(), rt.to_owned()));
    }
    if let Some(rec) = req.bench_reconstruction.as_deref().filter(|s| !s.is_empty()) {
        match rec {
            "native" => {
                extra_env.push(("LARP_UPSCALER".into(), "off".into()));
                extra_env.push(("LARP_TITLE_RENDER_SCALE".into(), "1/1".into()));
                extra_env.push(("LARP_TEXTURE_DETAIL".into(), "full".into()));
            }
            "title_taau" => {
                extra_env.push(("LARP_UPSCALER".into(), "off".into()));
                extra_env.push(("LARP_TEXTURE_DETAIL".into(), "full".into()));
            }
            "dlss_quality" => {
                extra_env.push(("LARP_UPSCALER".into(), "dlss".into()));
                extra_env.push(("LARP_UPSCALER_SCALE".into(), "0.667".into()));
            }
            "dlss_balanced" => {
                extra_env.push(("LARP_UPSCALER".into(), "dlss".into()));
                extra_env.push(("LARP_UPSCALER_SCALE".into(), "0.58".into()));
            }
            "dlss_performance" => {
                extra_env.push(("LARP_UPSCALER".into(), "dlss".into()));
                extra_env.push(("LARP_UPSCALER_SCALE".into(), "0.5".into()));
            }
            _ => {}
        }
        // Baseline benchmark always disables Frame Generation cleanly
        extra_env.push(("LARP_FRAME_GENERATION".into(), "off".into()));
        extra_env.push(("LARP_XESS_FG".into(), "0".into()));
    }
    process_runner.set_validator_launch(Some((jsonl_path.clone(), extra_env)));

    let duration_secs = if req.guided_benchmark {
        req.duration_secs.unwrap_or(120).max(20)
    } else {
        req.duration_secs.unwrap_or(0)
    };
    let initial_phase = if req.guided_benchmark {
        if req.guided_scene == "all_120s" {
            "walking".to_owned()
        } else {
            req.guided_scene.clone()
        }
    } else {
        "world_gameplay".to_owned()
    };

    let armed_before_launch = active_pid.is_none();
    let now = epoch_ms();
    let initial_marker = CaptureMarker {
        ts_ms: now,
        elapsed_sec: 0,
        state: initial_phase.clone(),
        source: if req.guided_benchmark { "guided_benchmark" } else { "auto_capture" }.into(),
    };
    write_markers(
        &markers_path,
        instrumented,
        capture_warning.as_deref(),
        std::slice::from_ref(&initial_marker),
    )?;

    let need_uac = req.elevate_presentmon && !can_direct;
    // When armed before launch with direct ETW, defer spawning PresentMon until Play spawns
    // the instrumented child PID (avoids premature --timed cutoff and matches exact PID).
    // With UAC elevation, launch PresentMon --process_name immediately so UAC runs cleanly on desktop
    // without timed expiry during game startup.
    let pmon_child = if let Some(ref pmon) = pmon_path {
        if armed_before_launch && !need_uac {
            None
        } else {
            let pmon_timed = if armed_before_launch { 0 } else { duration_secs };
            spawn_presentmon(pmon, &csv_path, active_pid, pmon_timed, need_uac)
                .ok()
                .flatten()
        }
    } else {
        None
    };

    let pmon_active = pmon_path.is_some()
        && (pmon_child.is_some() || need_uac || armed_before_launch);
    let state = Arc::new(CaptureState {
        capture_dir: capture_dir.clone(),
        presentmon_exe: pmon_path.clone(),
        presentmon_csv: csv_path.clone(),
        validator_jsonl: jsonl_path.clone(),
        markers_json: markers_path,
        elevated_presentmon: need_uac,
        instrumented,
        warning: capture_warning.clone(),
        armed_waiting: AtomicBool::new(armed_before_launch),
        pmon_child: Mutex::new(pmon_child),
        markers: Mutex::new(vec![initial_marker]),
        stop_signal: AtomicBool::new(false),
        guided_benchmark: req.guided_benchmark,
        guided_scene: req.guided_scene.clone(),
        duration_secs,
        start_epoch_ms: Mutex::new(now),
        config: req.config.clone(),
    });
    *runner.capture.lock().unwrap() = Some(state.clone());

    let msg = if let Some(ref w) = capture_warning {
        w.clone()
    } else if let Some(pid) = active_pid {
        if pmon_active {
            format!("Capturing instrumented PID {pid} via PresentMon + GPU pass telemetry…")
        } else {
            format!("Capturing instrumented PID {pid} via JSONL/logs (PresentMon direct ETW unavailable)…")
        }
    } else {
        "Capture armed: launch Play in Luffy WaveLauncher (auto-injecting LARP_VALIDATOR_LOG & GPU passes)…".into()
    };

    let _ = app.emit(
        "validator-capture-status",
        CaptureStatusEvent {
            capturing: true,
            guided: state.guided_benchmark,
            armed_waiting: armed_before_launch,
            instrumented,
            phase: if armed_before_launch { "armed".into() } else { initial_phase.clone() },
            remaining_secs: duration_secs,
            elapsed_secs: 0,
            presentmon_active: pmon_active,
            capture_dir: capture_dir.display().to_string(),
            jsonl_path: jsonl_path.display().to_string(),
            csv_path: csv_path.display().to_string(),
            warning: capture_warning.clone(),
            message: msg,
        },
    );

    if armed_before_launch || state.guided_benchmark {
        let app_bg = app.clone();
        let runner_bg = runner.clone();
        let proc_bg = process_runner.clone();
        let base_bg = base.clone();
        std::thread::spawn(move || {
            // Wait for instrumented Play launch & world entry when armed beforehand
            if armed_before_launch {
                let mut attached_pmon = state.pmon_child.lock().unwrap().is_some() || need_uac;
                let mut pid_seen_at: Option<std::time::Instant> = None;
                loop {
                    if state.stop_signal.load(Ordering::Acquire) {
                        return;
                    }
                    let (cur_pid, cur_inst, _) = proc_bg.active_instrumentation();
                    if let Some(pid) = cur_pid {
                        if pid_seen_at.is_none() {
                            pid_seen_at = Some(std::time::Instant::now());
                        }
                        if !attached_pmon && let Some(ref pmon) = state.presentmon_exe {
                            if let Ok(Some(ch)) = spawn_presentmon(pmon, &state.presentmon_csv, Some(pid), 0, false) {
                                *state.pmon_child.lock().unwrap() = Some(ch);
                                attached_pmon = true;
                            }
                        }
                        let entered_world = !state.guided_benchmark
                            || !state.armed_waiting.load(Ordering::Acquire)
                            || jsonl_has_world_gameplay(&state.validator_jsonl)
                            || pid_seen_at.is_some_and(|t| t.elapsed() >= Duration::from_secs(60));
                        if entered_world {
                            state.armed_waiting.store(false, Ordering::Release);
                            let world_ts = epoch_ms();
                            *state.start_epoch_ms.lock().unwrap() = world_ts;
                            if let Ok(mut mg) = state.markers.lock()
                                && let Some(first_m) = mg.first_mut()
                            {
                                first_m.ts_ms = world_ts;
                                first_m.elapsed_sec = 0;
                                let _ = write_markers(
                                    &state.markers_json,
                                    state.instrumented,
                                    state.warning.as_deref(),
                                    &mg,
                                );
                            }
                            let _ = app_bg.emit(
                                "validator-capture-status",
                                CaptureStatusEvent {
                                    capturing: true,
                                    guided: state.guided_benchmark,
                                    armed_waiting: false,
                                    instrumented: cur_inst || state.instrumented,
                                    phase: initial_phase.clone(),
                                    remaining_secs: state.duration_secs,
                                    elapsed_secs: 0,
                                    presentmon_active: attached_pmon,
                                    capture_dir: state.capture_dir.display().to_string(),
                                    jsonl_path: state.validator_jsonl.display().to_string(),
                                    csv_path: state.presentmon_csv.display().to_string(),
                                    warning: state.warning.clone(),
                                    message: format!(
                                        "Live telemetry active on PID {pid} ({}).",
                                        if state.guided_benchmark { "Guided 120s timer started" } else { "Auto Capture recording" }
                                    ),
                                },
                            );
                            break;
                        }
                        let waited = pid_seen_at.map_or(0, |t| t.elapsed().as_secs());
                        let _ = app_bg.emit(
                            "validator-capture-status",
                            CaptureStatusEvent {
                                capturing: true,
                                guided: state.guided_benchmark,
                                armed_waiting: true,
                                instrumented: cur_inst || state.instrumented,
                                phase: "loading".into(),
                                remaining_secs: state.duration_secs,
                                elapsed_secs: waited,
                                presentmon_active: attached_pmon,
                                capture_dir: state.capture_dir.display().to_string(),
                                jsonl_path: state.validator_jsonl.display().to_string(),
                                csv_path: state.presentmon_csv.display().to_string(),
                                warning: state.warning.clone(),
                                message: format!("Game loading (PID {pid}, {waited}s) — Guided 120s timer starts on world entry (or click a Scene Marker below to start now)…"),
                            },
                        );
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
            }
            if !state.guided_benchmark {
                return;
            }
            let total = state.duration_secs.max(20);
            let q = total / 4;
            let mut last_phase = if state.guided_scene == "all_120s" {
                "walking".to_owned()
            } else {
                state.guided_scene.clone()
            };
            for elapsed in 1..=total {
                std::thread::sleep(Duration::from_secs(1));
                if state.stop_signal.load(Ordering::Acquire) {
                    return;
                }
                let phase = if state.guided_scene == "all_120s" {
                    if elapsed < q {
                        "walking".to_owned()
                    } else if elapsed < q * 2 {
                        "driving".to_owned()
                    } else if elapsed < q * 3 {
                        "combat".to_owned()
                    } else {
                        "dense_world".to_owned()
                    }
                } else {
                    state.guided_scene.clone()
                };
                if phase != last_phase {
                    last_phase = phase.clone();
                    let _ = record_marker_on(&state, &phase, "guided_benchmark");
                }
                let _ = app_bg.emit(
                    "validator-capture-status",
                    CaptureStatusEvent {
                        capturing: true,
                        guided: true,
                        armed_waiting: false,
                        instrumented: state.instrumented,
                        phase: phase.clone(),
                        remaining_secs: total.saturating_sub(elapsed),
                        elapsed_secs: elapsed,
                        presentmon_active: pmon_active,
                        capture_dir: state.capture_dir.display().to_string(),
                        jsonl_path: state.validator_jsonl.display().to_string(),
                        csv_path: state.presentmon_csv.display().to_string(),
                        warning: state.warning.clone(),
                        message: format!(
                            "Guided 120s Benchmark — Phase: {} ({}s remaining)",
                            phase,
                            total.saturating_sub(elapsed)
                        ),
                    },
                );
            }
            let _ = stop_capture(app_bg, runner_bg, proc_bg, base_bg);
        });
    }

    Ok(())
}

fn spawn_presentmon(
    pmon_exe: &Path,
    csv_out: &Path,
    pid: Option<u32>,
    timed_secs: u64,
    elevate: bool,
) -> Result<Option<Child>> {
    let mut args = vec![
        "--session_name".to_owned(),
        "LuffyValidator".to_owned(),
        "--stop_existing_session".to_owned(),
        "--no_console_stats".to_owned(),
        "--track_frame_type".to_owned(),
        "--output_file".to_owned(),
        csv_out.display().to_string(),
    ];
    let exe_name = pmon_exe
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if exe_name.contains("2.") {
        args.push("--v2_metrics".to_owned());
    }
    if timed_secs > 0 {
        args.push("--timed".to_owned());
        args.push(timed_secs.to_string());
        args.push("--terminate_after_timed".to_owned());
    }
    if let Some(p) = pid {
        args.push("--process_id".to_owned());
        args.push(p.to_string());
    } else {
        for name in ["Luffy.exe", "Luffy.Dev.exe", "vodka.exe", "game_scarlett_master.exe"] {
            args.push("--process_name".to_owned());
            args.push(name.to_owned());
        }
    }

    if elevate {
        #[cfg(windows)]
        {
            let joined = args
                .iter()
                .map(|a| format!("'{}'", a.replace('\'', "''")))
                .collect::<Vec<_>>()
                .join(",");
            let ps = format!(
                "Start-Process -FilePath '{}' -ArgumentList {} -Verb RunAs -WindowStyle Hidden",
                pmon_exe.display().to_string().replace('\'', "''"),
                joined
            );
            crate::process::command("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
                .spawn()?;
        }
        return Ok(None);
    }

    let child = crate::process::command(pmon_exe)
        .args(&args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(Some(child))
}

fn terminate_presentmon(cap: &CaptureState) {
    if let Some(ref pmon) = cap.presentmon_exe {
        if cap.elevated_presentmon {
            #[cfg(windows)]
            {
                let ps = format!(
                    "Start-Process -FilePath '{}' -ArgumentList '--session_name','LuffyValidator','--terminate_existing_session' -Verb RunAs -WindowStyle Hidden -Wait",
                    pmon.display().to_string().replace('\'', "''"),
                );
                let _ = crate::process::command("powershell.exe")
                    .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
                    .output();
            }
        } else {
            let _ = crate::process::command(pmon)
                .args(["--session_name", "LuffyValidator", "--terminate_existing_session"])
                .output();
        }
    }
    if let Some(mut ch) = cap.pmon_child.lock().unwrap().take() {
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while std::time::Instant::now() < deadline {
            if let Ok(Some(_)) = ch.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = ch.kill();
        let _ = ch.wait();
    }
}

fn write_markers(
    path: &Path,
    instrumented: bool,
    warning: Option<&str>,
    markers: &[CaptureMarker],
) -> Result<()> {
    let json = serde_json::json!({
        "instrumented": instrumented,
        "warning": warning,
        "markers": markers,
    });
    fs::write(path, serde_json::to_string_pretty(&json)?)?;
    Ok(())
}

fn jsonl_has_world_gameplay(path: &Path) -> bool {
    let Ok(txt) = fs::read_to_string(path) else { return false };
    txt.contains("\"state\":\"world_gameplay\"")
        || txt.contains("\"state\":\"walking\"")
        || txt.contains("\"state\":\"driving\"")
        || txt.contains("\"state\":\"combat\"")
}

fn record_marker_on(cap: &CaptureState, state: &str, source: &str) -> Result<()> {
    cap.armed_waiting.store(false, Ordering::Release);
    let now = epoch_ms();
    let start_ms = *cap.start_epoch_ms.lock().unwrap();
    let elapsed_sec = now.saturating_sub(start_ms) / 1000;
    let marker = CaptureMarker {
        ts_ms: now,
        elapsed_sec,
        state: state.to_owned(),
        source: source.to_owned(),
    };
    let mut guard = cap.markers.lock().unwrap();
    guard.push(marker);
    write_markers(&cap.markers_json, cap.instrumented, cap.warning.as_deref(), &guard)?;
    Ok(())
}

pub fn mark_scene(runner: &ValidatorRunner, state: &str, source: &str) -> Result<()> {
    let guard = runner.capture.lock().unwrap();
    let cap = guard
        .as_ref()
        .context("No active capture session to attach marker to")?;
    record_marker_on(cap, state, source)
}

pub fn stop_capture(
    app: AppHandle,
    runner: ValidatorRunner,
    process_runner: crate::process::Runner,
    base: PathBuf,
) -> Result<()> {
    process_runner.set_validator_launch(None);
    let Some(cap) = runner.capture.lock().unwrap().take() else {
        return Ok(());
    };
    cap.stop_signal.store(true, Ordering::Release);
    terminate_presentmon(&cap);

    let elapsed_secs = epoch_ms().saturating_sub(*cap.start_epoch_ms.lock().unwrap()) / 1000;
    let _ = app.emit(
        "validator-capture-status",
        CaptureStatusEvent {
            capturing: false,
            guided: cap.guided_benchmark,
            armed_waiting: false,
            instrumented: cap.instrumented,
            phase: "analyzing".into(),
            remaining_secs: 0,
            elapsed_secs,
            presentmon_active: false,
            capture_dir: cap.capture_dir.display().to_string(),
            jsonl_path: cap.validator_jsonl.display().to_string(),
            csv_path: cap.presentmon_csv.display().to_string(),
            warning: cap.warning.clone(),
            message: cap.warning.as_ref().map_or_else(
                || "Capture stopped — analyzing captured gameplay trace & generating diagnostic bundle…".into(),
                |w| format!("Capture stopped WITH INCOMPLETE TELEMETRY ({w}) — analyzing PresentMon trace…"),
            ),
        },
    );

    let has_csv = cap
        .presentmon_csv
        .metadata()
        .is_ok_and(|m| m.len() > 20);
    let has_jsonl = cap
        .validator_jsonl
        .metadata()
        .is_ok_and(|m| m.len() > 10);

    let req = ValidatorRunRequest {
        mode: "live".into(),
        debug_layer: false,
        bench_pipelines: false,
        include_matrix: true,
        cache_dir: (!cap.config.paths.cache_dir.as_os_str().is_empty())
            .then(|| cap.config.paths.cache_dir.display().to_string()),
        game_dir: (!cap.config.paths.game_dir.as_os_str().is_empty())
            .then(|| cap.config.paths.game_dir.display().to_string()),
        runtime_exe: (!cap.config.paths.larp_exe.as_os_str().is_empty())
            .then(|| cap.config.paths.larp_exe.display().to_string()),
        log_path: None,
        validator_log_path: has_jsonl.then(|| cap.validator_jsonl.display().to_string()),
        presentmon_csv: has_csv.then(|| cap.presentmon_csv.display().to_string()),
        markers_path: cap
            .markers_json
            .is_file()
            .then(|| cap.markers_json.display().to_string()),
        auto_discover: true,
        reference_profile: None,
        ref_image: None,
        capture_image: None,
    };

    start_validation(app, runner, base, cap.config.paths.larp_exe.clone(), req)
}

pub fn export_diagnostic_bundle(
    base: &Path,
    report_path: Option<&Path>,
    destination_zip: &Path,
) -> Result<PathBuf> {
    let reports = reports_dir(base);
    let bundle_dir = reports
        .read_dir()
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.path().is_dir()
                && e.file_name()
                    .to_string_lossy()
                    .starts_with("luffy-bundle-")
        })
        .max_by_key(|e| {
            e.metadata()
                .and_then(|m| m.modified())
                .unwrap_or(UNIX_EPOCH)
        })
        .map(|e| e.path());

    let file = File::create(destination_zip).context("Creating diagnostic bundle zip")?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    if let Some(bdir) = bundle_dir {
        zip_dir_recursive(&bdir, &bdir, &mut zip, opts)?;
    } else if let Some(rp) = report_path.filter(|p| p.is_file()) {
        let name = rp.file_name().and_then(|s| s.to_str()).unwrap_or("report.json");
        zip.start_file(name, opts)?;
        zip.write_all(&fs::read(rp)?)?;
    } else {
        anyhow::bail!("No validator report or diagnostic bundle found yet. Run a test or capture first.");
    }
    zip.finish()?;
    Ok(destination_zip.to_path_buf())
}

fn zip_dir_recursive(
    root: &Path,
    dir: &Path,
    zip: &mut zip::ZipWriter<File>,
    opts: zip::write::SimpleFileOptions,
) -> Result<()> {
    for entry in fs::read_dir(dir)?.flatten() {
        let p = entry.path();
        let rel = p
            .strip_prefix(root)
            .unwrap_or(&p)
            .to_string_lossy()
            .replace('\\', "/");
        if p.is_dir() {
            zip.add_directory(format!("{rel}/"), opts)?;
            zip_dir_recursive(root, &p, zip, opts)?;
        } else if p.is_file() {
            zip.start_file(rel, opts)?;
            zip.write_all(&fs::read(&p)?)?;
        }
    }
    Ok(())
}

pub fn compare_images(
    base: &Path,
    larp_exe: &Path,
    reference: &str,
    capture: &str,
    ref_meta: Option<&str>,
    cap_meta: Option<&str>,
) -> Result<serde_json::Value> {
    let exe = find_validator_exe(base, larp_exe)?;
    let out_dir = reports_dir(base);
    fs::create_dir_all(&out_dir)?;
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let heatmap = out_dir.join(format!("heatmap-{ts}.png"));

    let mut cmd = crate::process::command(exe);
    cmd.arg("compare-images")
        .arg(reference)
        .arg(capture)
        .arg("--heatmap-out")
        .arg(&heatmap)
        .arg("--json");
    if let Some(m) = ref_meta.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.arg("--ref-meta").arg(m);
    }
    if let Some(m) = cap_meta.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.arg("--cap-meta").arg(m);
    }
    let out = cmd.output().context("Running compare-images")?;
    ensure!(
        out.status.success(),
        "compare-images failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(serde_json::from_slice(&out.stdout)?)
}

pub fn compare_builds(
    base: &Path,
    larp_exe: &Path,
    baseline: &str,
    candidate: &str,
) -> Result<serde_json::Value> {
    let exe = find_validator_exe(base, larp_exe)?;
    let out_dir = reports_dir(base);
    fs::create_dir_all(&out_dir)?;
    let out = crate::process::command(exe)
        .arg("compare-builds")
        .arg(baseline)
        .arg(candidate)
        .arg("--out-dir")
        .arg(&out_dir)
        .arg("--json")
        .output()
        .context("Running compare-builds")?;
    ensure!(
        out.status.success(),
        "compare-builds failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(serde_json::from_slice(&out.stdout)?)
}

pub fn list_reports(base: &Path) -> Vec<ReportEntry> {
    let dir = reports_dir(base);
    let mut list = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else { return list };
    for e in entries.flatten() {
        let p = e.path();
        if !p.is_file() {
            continue;
        }
        let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
        if !matches!(ext.as_str(), "json" | "csv" | "html") {
            continue;
        }
        let meta = e.metadata().ok();
        let mod_ts = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        list.push(ReportEntry {
            name: p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_owned(),
            path: p.display().to_string(),
            kind: ext,
            size_bytes: meta.map_or(0, |m| m.len()),
            modified_epoch: mod_ts,
        });
    }
    list.sort_by(|a, b| b.modified_epoch.cmp(&a.modified_epoch).then_with(|| a.name.cmp(&b.name)));
    list
}

pub fn read_image_data_url(path: &Path) -> Result<String> {
    let meta = fs::metadata(path).context("Reading image metadata")?;
    ensure!(meta.len() <= 24 * 1024 * 1024, "Image exceeds 24 MiB preview limit");
    let bytes = fs::read(path).context("Reading image file")?;
    let mime = match path.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "bmp" => "image/bmp",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        _ => "image/png",
    };
    Ok(format!("data:{mime};base64,{}", encode_base64(&bytes)))
}

fn encode_base64(input: &[u8]) -> String {
    const TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        out.push(TBL[((n >> 18) & 0x3f) as usize] as char);
        out.push(TBL[((n >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 { TBL[((n >> 6) & 0x3f) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TBL[(n & 0x3f) as usize] as char } else { '=' });
    }
    out
}

pub fn resolve_inspector_dir(base: &Path, config: &crate::config::Config) -> PathBuf {
    if let Some(env) = std::env::var_os("LARP_INSPECTOR_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
    {
        return env;
    }
    if !config.paths.data_dir.as_os_str().is_empty() {
        return config.paths.data_dir.join("inspector");
    }
    base.join("inspector")
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectorArmRequest {
    pub armed: bool,
    pub anomalies: bool,
    pub auto_capture: bool,
    pub gpu_passes: bool,
    pub hotkeys: String,
    pub config: crate::config::Config,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectorCommandRequest {
    pub action: String,
    pub label: Option<String>,
    pub reason: Option<String>,
    pub enabled: Option<bool>,
    pub hotkeys_json: Option<serde_json::Value>,
    pub config: crate::config::Config,
}

pub fn inspector_arm(
    base: &Path,
    process_runner: &crate::process::Runner,
    req: InspectorArmRequest,
) -> Result<crate::process::InspectorLaunchConfig> {
    let dir = resolve_inspector_dir(base, &req.config);
    if req.armed {
        fs::create_dir_all(&dir)?;
        if !req.hotkeys.trim().is_empty() {
            // Also persist hotkeys spec for reload consistency
            let _ = fs::write(dir.join("hotkeys-spec.txt"), req.hotkeys.trim().as_bytes());
        }
    }
    let cfg = crate::process::InspectorLaunchConfig {
        armed: req.armed,
        anomalies: req.anomalies,
        auto_capture: req.auto_capture,
        gpu_passes: req.gpu_passes,
        hotkeys: req.hotkeys,
    };
    process_runner.set_inspector_launch(cfg.clone());
    Ok(cfg)
}

pub fn inspector_command(base: &Path, req: InspectorCommandRequest) -> Result<String> {
    let dir = resolve_inspector_dir(base, &req.config);
    fs::create_dir_all(&dir)?;
    let mut payload = serde_json::Map::new();
    payload.insert("action".into(), serde_json::Value::String(req.action.clone()));
    if let Some(l) = req.label.filter(|s| !s.is_empty()) {
        payload.insert("label".into(), serde_json::Value::String(l));
    }
    if let Some(r) = req.reason.filter(|s| !s.is_empty()) {
        payload.insert("reason".into(), serde_json::Value::String(r));
    }
    if let Some(b) = req.enabled {
        payload.insert("enabled".into(), serde_json::Value::Bool(b));
    }
    if let Some(hk) = req.hotkeys_json {
        let hk_str = serde_json::to_string_pretty(&hk)?;
        let _ = fs::write(dir.join("hotkeys.json"), hk_str.as_bytes());
        if let Some(obj) = hk.as_object() {
            for (k, v) in obj {
                payload.insert(k.clone(), v.clone());
            }
        }
    }
    payload.insert("source".into(), serde_json::Value::String("wavelauncher".into()));
    let cmd_path = dir.join("command.json");
    let tmp = dir.join("command.json.tmp");
    fs::write(&tmp, serde_json::to_string(&payload)?.as_bytes())?;
    fs::rename(&tmp, &cmd_path)?;
    Ok(cmd_path.display().to_string())
}

pub fn inspector_status(
    base: &Path,
    process_runner: &crate::process::Runner,
    config: &crate::config::Config,
) -> serde_json::Value {
    let dir = resolve_inspector_dir(base, config);
    let arm_cfg = process_runner.get_inspector_launch();
    let live_path = dir.join("live-status.json");
    let live_status = fs::read_to_string(&live_path)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());

    let mut events = Vec::new();
    if let Ok(txt) = fs::read_to_string(dir.join("inspector-events.jsonl")) {
        let lines: Vec<&str> = txt.lines().filter(|l| !l.trim().is_empty()).collect();
        let start = lines.len().saturating_sub(30);
        for line in lines[start..].iter().rev() {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(line) {
                events.push(val);
            }
        }
    }

    let mut bundles = Vec::new();
    if let Ok(entries) = fs::read_dir(dir.join("bundles")) {
        let mut dirs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        dirs.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
        for bdir in dirs.into_iter().take(25) {
            let name = bdir.file_name().and_then(|s| s.to_str()).unwrap_or("").to_owned();
            let kind = if name.starts_with("bug-") { "bug" } else { "diag" };
            let meta = fs::read_to_string(bdir.join("metadata.json"))
                .ok()
                .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
            let shot = bdir.join("screenshot.png");
            bundles.push(serde_json::json!({
                "name": name,
                "kind": kind,
                "path": bdir.display().to_string(),
                "hasScreenshot": shot.is_file(),
                "screenshotPath": shot.is_file().then(|| shot.display().to_string()),
                "metadata": meta,
            }));
        }
    }

    serde_json::json!({
        "inspectorDir": dir.display().to_string(),
        "armConfig": arm_cfg,
        "liveStatus": live_status,
        "events": events,
        "bundles": bundles,
    })
}

pub fn inspector_read_bundle(bundle_dir: &Path) -> Result<serde_json::Value> {
    ensure!(bundle_dir.is_dir(), "Bundle directory does not exist");
    let metadata = fs::read_to_string(bundle_dir.join("metadata.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
    let render_state = fs::read_to_string(bundle_dir.join("render-state.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
    let inputs = fs::read_to_string(bundle_dir.join("inputs-30s.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
    let telemetry_lines: Vec<serde_json::Value> = fs::read_to_string(bundle_dir.join("telemetry-30s.jsonl"))
        .map(|t| {
            let lines: Vec<&str> = t.lines().filter(|l| !l.trim().is_empty()).collect();
            let tail_start = lines.len().saturating_sub(20);
            lines[tail_start..]
                .iter()
                .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
                .collect()
        })
        .unwrap_or_default();
    let telemetry_count = fs::read_to_string(bundle_dir.join("telemetry-30s.jsonl"))
        .map(|t| t.lines().filter(|l| !l.trim().is_empty()).count())
        .unwrap_or(0);
    let log_tail = fs::read_to_string(bundle_dir.join("runtime-log-tail.txt")).ok();
    let screenshot = bundle_dir.join("screenshot.png");
    let screenshot_data_url = if screenshot.is_file() {
        read_image_data_url(&screenshot).ok()
    } else {
        None
    };
    Ok(serde_json::json!({
        "bundleDir": bundle_dir.display().to_string(),
        "metadata": metadata,
        "renderState": render_state,
        "inputs": inputs,
        "telemetryCount": telemetry_count,
        "telemetryTail": telemetry_lines,
        "logTail": log_tail,
        "screenshotDataUrl": screenshot_data_url,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zip_bundle_includes_nested_raw_and_bottleneck_files() {
        let tmp = tempfile::tempdir().unwrap();
        let reports = tmp.path().join("validator-reports");
        let bdir = reports.join("luffy-bundle-100");
        fs::create_dir_all(bdir.join("raw")).unwrap();
        fs::write(bdir.join("report.json"), b"{}").unwrap();
        fs::write(bdir.join("bottlenecks.md"), b"# bottlenecks").unwrap();
        fs::write(bdir.join("raw/presentmon.csv"), b"FrameTime\n33.3\n").unwrap();
        let out_zip = tmp.path().join("out.zip");
        export_diagnostic_bundle(tmp.path(), None, &out_zip).unwrap();
        assert!(out_zip.is_file());
        let arc = zip::ZipArchive::new(File::open(&out_zip).unwrap()).unwrap();
        let names: Vec<_> = (0..arc.len()).map(|i| arc.name_for_index(i).unwrap().to_owned()).collect();
        assert!(names.iter().any(|n| n == "report.json"));
        assert!(names.iter().any(|n| n == "bottlenecks.md"));
        assert!(names.iter().any(|n| n == "raw/presentmon.csv"));
    }
}
