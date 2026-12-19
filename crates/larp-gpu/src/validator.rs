//! Opt-in zero-overhead-when-disabled Validator JSONL telemetry stream.
//!
//! Normal gameplay never sets `LARP_VALIDATOR_LOG`, so `enabled()` stays
//! `false` via a single `OnceLock` load and does zero allocations or I/O.

use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, SyncSender};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

static TX: OnceLock<Option<SyncSender<String>>> = OnceLock::new();

fn init_channel() -> Option<SyncSender<String>> {
    let path = std::env::var_os("LARP_VALIDATOR_LOG")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = std::fs::create_dir_all(parent);
    }
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .ok()?;
    let (tx, rx) = mpsc::sync_channel::<String>(2048);
    let _ = std::thread::Builder::new()
        .name("luffy-validator-log".to_owned())
        .spawn(move || drain_writer(file, rx));
    Some(tx)
}

fn drain_writer(file: File, rx: mpsc::Receiver<String>) {
    let mut writer = BufWriter::with_capacity(64 * 1024, file);
    while let Ok(line) = rx.recv() {
        if writer.write_all(line.as_bytes()).is_err() || writer.write_all(b"\n").is_err() {
            break;
        }
        while let Ok(next) = rx.try_recv() {
            if writer.write_all(next.as_bytes()).is_err() || writer.write_all(b"\n").is_err() {
                break;
            }
        }
        let _ = writer.flush();
    }
    let _ = writer.flush();
}

#[inline]
pub fn enabled() -> bool {
    TX.get_or_init(init_channel).is_some()
}

#[inline]
pub(crate) fn gpu_passes_enabled() -> bool {
    static GPU_PASSES: OnceLock<bool> = OnceLock::new();
    *GPU_PASSES.get_or_init(|| {
        enabled()
            && std::env::var("LARP_VALIDATOR_GPU_PASSES")
                .is_ok_and(|v| !v.is_empty() && v != "0")
    })
}

pub(crate) fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

pub(crate) fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
}

fn send(line: String) {
    if let Some(tx) = TX.get_or_init(init_channel) {
        let _ = tx.try_send(line);
    }
}

pub(crate) fn emit_memory_summary(
    card_mb: u64,
    budget_mb: u64,
    target_mb: u64,
    pressure_level: u32,
    free_layer_mb: u64,
    heaps_mb: u64,
    taken_mb: u64,
    kept_mb: u64,
    pipelines_resident: u64,
) {
    if !enabled() {
        return;
    }
    send(format!(
        "{{\"ts_ms\":{},\"kind\":\"memory_summary\",\"card_mb\":{card_mb},\"budget_mb\":{budget_mb},\"target_mb\":{target_mb},\"pressure_level\":{pressure_level},\"free_layer_mb\":{free_layer_mb},\"heaps_mb\":{heaps_mb},\"taken_mb\":{taken_mb},\"kept_mb\":{kept_mb},\"pipelines_resident\":{pipelines_resident}}}",
        now_ms()
    ));
}

pub(crate) fn emit_pressure_change(level: u32, card_over: bool, pool_mb: u64, budget_mb: u64) {
    if !enabled() {
        return;
    }
    send(format!(
        "{{\"ts_ms\":{},\"kind\":\"pressure_change\",\"level\":{level},\"card_over\":{card_over},\"pool_mb\":{pool_mb},\"budget_mb\":{budget_mb}}}",
        now_ms()
    ));
}

pub(crate) fn emit_frame_window(
    fps: f64,
    frame_ms: f64,
    cpu_submit_ms: f64,
    gpu_wait_ms: f64,
    copy_ms: f64,
    draws_per_frame: f64,
    dropped_per_frame: f64,
) {
    if !enabled() {
        return;
    }
    send(format!(
        "{{\"ts_ms\":{},\"kind\":\"frame_window\",\"fps\":{fps:.3},\"frame_ms\":{frame_ms:.3},\"cpu_submit_ms\":{cpu_submit_ms:.3},\"gpu_wait_ms\":{gpu_wait_ms:.3},\"copy_ms\":{copy_ms:.3},\"draws_per_frame\":{draws_per_frame:.1},\"dropped_per_frame\":{dropped_per_frame:.2}}}",
        now_ms()
    ));
}

pub(crate) fn emit_pipeline_stall(key: &str, waited_ms: f64, made_here: bool) {
    if !enabled() {
        return;
    }
    let k = json_escape(key);
    send(format!(
        "{{\"ts_ms\":{},\"kind\":\"pipeline_stall\",\"key\":\"{k}\",\"waited_ms\":{waited_ms:.3},\"made_here\":{made_here}}}",
        now_ms()
    ));
}

pub(crate) struct FrameSampleData {
    pub dt_ms: f64,
    pub present_ms: f64,
    pub dlssfg_ms: f64,
    pub prep_ms: f64,
    pub pre_prep_ms: f64,
    pub gpu_wait_ms: f64,
    pub thin_wait_ms: f64,
    pub reflex_ms: f64,
    pub frame_wait_ms: f64,
    pub heapfeed_ms: f64,
    pub pso_wait_ms: f64,
    pub copies_ms: f64,
    pub copyback_ms: f64,
    pub draws: u64,
    pub making: u64,
    pub startup_active: bool,
    pub menu_locked: bool,
    pub block_locked: bool,
    pub vehicle: bool,
    pub fg_each: u32,
    pub state: &'static str,
}

pub(crate) fn emit_frame_sample(s: &FrameSampleData) {
    if !enabled() {
        return;
    }
    let output = crate::host::swapchain_size();
    let measured = crate::inspector::measured_render_size(output, crate::dlss::dispatch_sizes());
    let render = measured.unwrap_or_default();
    send(format!(
        "{{\"ts_ms\":{},\"kind\":\"frame_sample\",\"state\":\"{}\",\"dt_ms\":{:.3},\"present_ms\":{:.3},\"dlssfg_ms\":{:.3},\"prep_ms\":{:.3},\"pre_prep_ms\":{:.3},\"gpu_wait_ms\":{:.3},\"thin_wait_ms\":{:.3},\"reflex_ms\":{:.3},\"frame_wait_ms\":{:.3},\"heapfeed_ms\":{:.3},\"pso_wait_ms\":{:.3},\"copies_ms\":{:.3},\"copyback_ms\":{:.3},\"draws\":{},\"making\":{},\"startup_active\":{},\"menu_locked\":{},\"block_locked\":{},\"vehicle\":{},\"fg_each\":{},\"pid\":{},\"output_res\":[{},{}],\"internal_res\":[{},{}],\"internal_res_known\":{},\"upscaler\":\"{}\"}}",
        now_ms(),
        s.state,
        s.dt_ms,
        s.present_ms,
        s.dlssfg_ms,
        s.prep_ms,
        s.pre_prep_ms,
        s.gpu_wait_ms,
        s.thin_wait_ms,
        s.reflex_ms,
        s.frame_wait_ms,
        s.heapfeed_ms,
        s.pso_wait_ms,
        s.copies_ms,
        s.copyback_ms,
        s.draws,
        s.making,
        s.startup_active,
        s.menu_locked,
        s.block_locked,
        s.vehicle,
        s.fg_each,
        std::process::id(),
        output[0], output[1], render[0], render[1], measured.is_some(),
        crate::inspector::upscaler_name(crate::dlss::upscaler()),
    ));
}

pub(crate) fn emit_state_marker(state: &str, source: &str) {
    if !enabled() {
        return;
    }
    send(format!(
        "{{\"ts_ms\":{},\"kind\":\"state_marker\",\"state\":\"{}\",\"source\":\"{}\"}}",
        now_ms(),
        json_escape(state),
        json_escape(source),
    ));
}

pub(crate) fn emit_gpu_pass_summary(
    frames: f64,
    gfx_ms: f64,
    compute_ms: f64,
    rt_ms: f64,
    passes: &[(&str, &str, f64, f64, f64, bool)],
) {
    if !enabled() {
        return;
    }
    let mut pass_json = String::from("[");
    for (i, (name, queue, avg_ms, stretches, longest_ms, is_rt)) in passes.iter().enumerate() {
        if i > 0 {
            pass_json.push(',');
        }
        use std::fmt::Write as _;
        let _ = write!(
            pass_json,
            "{{\"name\":\"{}\",\"queue\":\"{}\",\"avg_ms\":{avg_ms:.3},\"stretches\":{stretches:.2},\"longest_ms\":{longest_ms:.3},\"is_rt\":{is_rt}}}",
            json_escape(name),
            json_escape(queue),
        );
    }
    pass_json.push(']');
    send(format!(
        "{{\"ts_ms\":{},\"kind\":\"gpu_pass_summary\",\"frames\":{frames:.0},\"gfx_ms\":{gfx_ms:.3},\"compute_ms\":{compute_ms:.3},\"rt_ms\":{rt_ms:.3},\"passes\":{pass_json}}}",
        now_ms()
    ));
}

/// The 11-stage rendering correctness contract from guest request to presentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum ContractStage {
    GuestRequest = 0,
    ShaderTranslation = 1,
    PipelineSelection = 2,
    DescriptorBinding = 3,
    ResourceState = 4,
    CommandRecording = 5,
    GpuSubmission = 6,
    GpuCompletion = 7,
    ResourceOutput = 8,
    SubsequentConsumer = 9,
    FinalPresentation = 10,
}

impl ContractStage {
    pub const COUNT: usize = 11;

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::GuestRequest => "guest_request",
            Self::ShaderTranslation => "shader_translation",
            Self::PipelineSelection => "pipeline_selection",
            Self::DescriptorBinding => "descriptor_binding",
            Self::ResourceState => "resource_state",
            Self::CommandRecording => "command_recording",
            Self::GpuSubmission => "gpu_submission",
            Self::GpuCompletion => "gpu_completion",
            Self::ResourceOutput => "resource_output",
            Self::SubsequentConsumer => "subsequent_consumer",
            Self::FinalPresentation => "final_presentation",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContractStatus {
    Requested,
    Pending,
    Ready,
    Recorded,
    Submitted,
    Completed,
    Consumed,
    Failed,
    Unknown,
}

impl ContractStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Requested => "requested",
            Self::Pending => "pending",
            Self::Ready => "ready",
            Self::Recorded => "recorded",
            Self::Submitted => "submitted",
            Self::Completed => "completed",
            Self::Consumed => "consumed",
            Self::Failed => "failed",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerificationState {
    Confirmed,
    Failed,
    Unknown,
}

/// Per-operation trace tracking resource identity, generation, and explicit stage evidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderContractTrace {
    pub operation: &'static str,
    pub resource_id: u64,
    pub generation: u64,
    pub stages: [ContractStatus; ContractStage::COUNT],
}

impl RenderContractTrace {
    pub fn new(operation: &'static str, resource_id: u64, generation: u64) -> Self {
        Self {
            operation,
            resource_id,
            generation,
            stages: [ContractStatus::Unknown; ContractStage::COUNT],
        }
    }

    pub fn set(&mut self, stage: ContractStage, status: ContractStatus) {
        self.stages[stage as usize] = status;
    }

    pub fn stage(&self, stage: ContractStage) -> ContractStatus {
        self.stages[stage as usize]
    }

    /// Distinguishes API submission from fence-verified completion and consumer readback.
    pub fn verification(&self) -> VerificationState {
        if self.stages.contains(&ContractStatus::Failed) {
            return VerificationState::Failed;
        }
        if self.stage(ContractStage::GpuCompletion) == ContractStatus::Completed
            && matches!(
                self.stage(ContractStage::SubsequentConsumer),
                ContractStatus::Consumed | ContractStatus::Ready
            )
        {
            return VerificationState::Confirmed;
        }
        VerificationState::Unknown
    }
}

pub(crate) fn emit_contract_trace(trace: &RenderContractTrace) {
    if !enabled() {
        return;
    }
    let verification = match trace.verification() {
        VerificationState::Confirmed => "confirmed",
        VerificationState::Failed => "failed",
        VerificationState::Unknown => "unknown",
    };
    send(format!(
        "{{\"ts_ms\":{},\"kind\":\"render_contract\",\"op\":\"{}\",\"resource_id\":{},\"generation\":{},\"gpu_submission\":\"{}\",\"gpu_completion\":\"{}\",\"consumer\":\"{}\",\"verification\":\"{}\"}}",
        now_ms(),
        json_escape(trace.operation),
        trace.resource_id,
        trace.generation,
        trace.stage(ContractStage::GpuSubmission).as_str(),
        trace.stage(ContractStage::GpuCompletion).as_str(),
        trace.stage(ContractStage::SubsequentConsumer).as_str(),
        verification,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contract_never_reports_confirmed_from_api_submission_alone() {
        let mut trace = RenderContractTrace::new("rt_shadow_trace", 0xDEAD_BEEF, 42);
        trace.set(ContractStage::GuestRequest, ContractStatus::Requested);
        trace.set(ContractStage::ShaderTranslation, ContractStatus::Ready);
        trace.set(ContractStage::PipelineSelection, ContractStatus::Ready);
        trace.set(ContractStage::CommandRecording, ContractStatus::Recorded);
        trace.set(ContractStage::GpuSubmission, ContractStatus::Submitted);

        // Submitted without fence completion or consumer evidence must remain Unknown.
        assert_eq!(trace.verification(), VerificationState::Unknown);

        // Fence completion alone without consumer confirmation still remains Unknown.
        trace.set(ContractStage::GpuCompletion, ContractStatus::Completed);
        assert_eq!(trace.verification(), VerificationState::Unknown);

        // Only when both fence completion and subsequent consumer are observed is it Confirmed.
        trace.set(ContractStage::SubsequentConsumer, ContractStatus::Consumed);
        assert_eq!(trace.verification(), VerificationState::Confirmed);

        // Any failed stage promotes to Failed.
        trace.set(ContractStage::ResourceOutput, ContractStatus::Failed);
        assert_eq!(trace.verification(), VerificationState::Failed);
    }
}
