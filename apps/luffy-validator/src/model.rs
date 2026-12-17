use std::collections::BTreeMap;

use crate::json::{Json, opt_bool, opt_f64, opt_str, opt_u64};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidatorMode {
    StandaloneGpu,
    LiveRuntime,
    XboxReference,
}

impl ValidatorMode {
    pub fn as_str(self) -> &'static str {
        match self {
            ValidatorMode::StandaloneGpu => "standalone",
            ValidatorMode::LiveRuntime => "live",
            ValidatorMode::XboxReference => "reference",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provenance {
    VerifiedConsoleMeasurement,
    LuffyRuntimeSetting,
    Inferred,
    Unknown,
}

impl Provenance {
    pub fn as_str(self) -> &'static str {
        match self {
            Provenance::VerifiedConsoleMeasurement => "verified_console_measurement",
            Provenance::LuffyRuntimeSetting => "luffy_runtime_setting",
            Provenance::Inferred => "inferred",
            Provenance::Unknown => "unknown",
        }
    }

    #[allow(dead_code)]
    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "verified_console_measurement" | "verified" => Provenance::VerifiedConsoleMeasurement,
            "luffy_runtime_setting" | "luffy_setting" => Provenance::LuffyRuntimeSetting,
            "inferred" => Provenance::Inferred,
            _ => Provenance::Unknown,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestStatus {
    Pass,
    Fail,
    Unverified,
}

impl TestStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            TestStatus::Pass => "pass",
            TestStatus::Fail => "fail",
            TestStatus::Unverified => "unverified",
        }
    }

    #[allow(dead_code)]
    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "pass" => TestStatus::Pass,
            "fail" => TestStatus::Fail,
            _ => TestStatus::Unverified,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ExecutableStamp {
    pub name: String,
    pub path: Option<String>,
    pub exists: bool,
    pub sha256: Option<String>,
    pub size_bytes: Option<u64>,
}

impl ExecutableStamp {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("name", Json::Str(self.name.clone())),
            ("path", opt_str(&self.path)),
            ("exists", Json::Bool(self.exists)),
            ("sha256", opt_str(&self.sha256)),
            ("sizeBytes", opt_u64(self.size_bytes)),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct HostProvenance {
    pub adapter: String,
    pub vendor_id: String,
    pub driver_version: String,
    pub os_version: String,
    pub vram_total_mb: u64,
    pub sys_ram_total_mb: u64,
    pub logical_cores: usize,
    pub dxr_tier: i32,
    pub dxr_label: String,
    pub sm_6_6: bool,
    pub wave_lane_min: u32,
    pub debug_layer: bool,
    pub git_commit: String,
    pub git_dirty: Option<bool>,
    pub timestamp_utc: String,
    pub executables: Vec<ExecutableStamp>,
    pub effective_settings: BTreeMap<String, String>,
}

impl HostProvenance {
    pub fn to_json(&self) -> Json {
        let mut settings = BTreeMap::new();
        for (k, v) in &self.effective_settings {
            settings.insert(k.clone(), Json::Str(v.clone()));
        }
        Json::obj(vec![
            ("adapter", Json::Str(self.adapter.clone())),
            ("vendorId", Json::Str(self.vendor_id.clone())),
            ("driverVersion", Json::Str(self.driver_version.clone())),
            ("osVersion", Json::Str(self.os_version.clone())),
            ("vramTotalMb", Json::Num(self.vram_total_mb as f64)),
            ("sysRamTotalMb", Json::Num(self.sys_ram_total_mb as f64)),
            ("logicalCores", Json::Num(self.logical_cores as f64)),
            ("dxrTier", Json::Num(self.dxr_tier as f64)),
            ("dxrLabel", Json::Str(self.dxr_label.clone())),
            ("sm66", Json::Bool(self.sm_6_6)),
            ("waveLaneMin", Json::Num(self.wave_lane_min as f64)),
            ("debugLayer", Json::Bool(self.debug_layer)),
            ("gitCommit", Json::Str(self.git_commit.clone())),
            ("gitDirty", opt_bool(self.git_dirty)),
            ("timestampUtc", Json::Str(self.timestamp_utc.clone())),
            (
                "executables",
                Json::Arr(self.executables.iter().map(ExecutableStamp::to_json).collect()),
            ),
            ("effectiveSettings", Json::Obj(settings)),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct ObservedField {
    pub key: String,
    pub label: String,
    pub value: String,
    pub provenance: Provenance,
    pub source: String,
}

impl ObservedField {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("key", Json::Str(self.key.clone())),
            ("label", Json::Str(self.label.clone())),
            ("value", Json::Str(self.value.clone())),
            ("provenance", Json::Str(self.provenance.as_str().into())),
            ("source", Json::Str(self.source.clone())),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct ReferenceProfile {
    pub id: String,
    pub name: String,
    pub description: String,
    pub fields: Vec<ObservedField>,
}

impl ReferenceProfile {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("id", Json::Str(self.id.clone())),
            ("name", Json::Str(self.name.clone())),
            ("description", Json::Str(self.description.clone())),
            ("fields", Json::Arr(self.fields.iter().map(ObservedField::to_json).collect())),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct CheckResult {
    pub id: String,
    pub name: String,
    pub category: String,
    pub tier: String,
    pub status: TestStatus,
    pub expected: String,
    pub measured: String,
    pub detail: String,
    pub duration_ms: f64,
}

impl CheckResult {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("id", Json::Str(self.id.clone())),
            ("name", Json::Str(self.name.clone())),
            ("category", Json::Str(self.category.clone())),
            ("tier", Json::Str(self.tier.clone())),
            ("status", Json::Str(self.status.as_str().into())),
            ("expected", Json::Str(self.expected.clone())),
            ("measured", Json::Str(self.measured.clone())),
            ("detail", Json::Str(self.detail.clone())),
            ("durationMs", Json::Num(self.duration_ms)),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct GraphicsReport {
    pub passed: usize,
    pub failed: usize,
    pub unverified: usize,
    pub tests: Vec<CheckResult>,
}

impl GraphicsReport {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("passed", Json::Num(self.passed as f64)),
            ("failed", Json::Num(self.failed as f64)),
            ("unverified", Json::Num(self.unverified as f64)),
            ("tests", Json::Arr(self.tests.iter().map(CheckResult::to_json).collect())),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct RtPassTiming {
    pub pass: String,
    pub duration_ms: f64,
    pub status: TestStatus,
    pub detail: String,
}

impl RtPassTiming {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("pass", Json::Str(self.pass.clone())),
            ("durationMs", Json::Num(self.duration_ms)),
            ("status", Json::Str(self.status.as_str().into())),
            ("detail", Json::Str(self.detail.clone())),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct RayTracingReport {
    pub rt_requested: bool,
    pub rt_supported: bool,
    pub rt_active: bool,
    pub rt_output_validated: bool,
    pub live_runtime_rt_status: TestStatus,
    pub live_runtime_detail: String,
    pub blas_build_ms: f64,
    pub tlas_build_ms: f64,
    pub tlas_update_ms: f64,
    pub rayquery_dispatch_ms: f64,
    pub temporal_denoise_ms: f64,
    pub pass_timings: Vec<RtPassTiming>,
    pub checks: Vec<CheckResult>,
}

impl RayTracingReport {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("rtRequested", Json::Bool(self.rt_requested)),
            ("rtSupported", Json::Bool(self.rt_supported)),
            ("rtActive", Json::Bool(self.rt_active)),
            ("rtOutputValidated", Json::Bool(self.rt_output_validated)),
            ("liveRuntimeRtStatus", Json::Str(self.live_runtime_rt_status.as_str().into())),
            ("liveRuntimeDetail", Json::Str(self.live_runtime_detail.clone())),
            ("blasBuildMs", Json::Num(self.blas_build_ms)),
            ("tlasBuildMs", Json::Num(self.tlas_build_ms)),
            ("tlasUpdateMs", Json::Num(self.tlas_update_ms)),
            ("rayqueryDispatchMs", Json::Num(self.rayquery_dispatch_ms)),
            ("temporalDenoiseMs", Json::Num(self.temporal_denoise_ms)),
            (
                "passTimings",
                Json::Arr(self.pass_timings.iter().map(RtPassTiming::to_json).collect()),
            ),
            ("checks", Json::Arr(self.checks.iter().map(CheckResult::to_json).collect())),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct WorkerBenchPoint {
    pub workers: usize,
    pub cold_ms: f64,
    pub cold_psos_per_sec: f64,
    pub warm_ms: f64,
    pub warm_psos_per_sec: f64,
    pub ram_delta_mb: f64,
}

impl WorkerBenchPoint {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("workers", Json::Num(self.workers as f64)),
            ("coldMs", Json::Num(self.cold_ms)),
            ("coldPsosPerSec", Json::Num(self.cold_psos_per_sec)),
            ("warmMs", Json::Num(self.warm_ms)),
            ("warmPsosPerSec", Json::Num(self.warm_psos_per_sec)),
            ("ramDeltaMb", Json::Num(self.ram_delta_mb)),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct PipelineReport {
    pub cache_dir: Option<String>,
    pub cache_present: bool,
    pub total_discovered: u64,
    pub unique_keys: u64,
    pub duplicate_requests: u64,
    pub graphics_pipelines: u64,
    pub mesh_pipelines: u64,
    pub compute_pipelines: u64,
    pub other_pipelines: u64,
    pub required_drawn_or_compute: u64,
    pub speculative_unused: u64,
    pub canonical_dedup_candidates: u64,
    pub quad_variants: u64,
    pub warm_manifest_entries: u64,
    pub cached_blobs_count: u64,
    pub cached_blobs_mb: f64,
    pub shader_cache_files: u64,
    pub shader_cache_mb: f64,
    pub log_shader_translate_ms: Option<f64>,
    pub log_pso_compile_ms: Option<f64>,
    pub log_cache_hits: Option<u64>,
    pub log_cache_misses: Option<u64>,
    pub log_failed_pipelines: u64,
    pub log_missing_pipelines: u64,
    pub log_first_use_stalls: u64,
    pub log_worst_stall_ms: Option<f64>,
    pub root_cause_88497: String,
    pub dedup_recommendations: Vec<String>,
    pub isolated_bench_dir: Option<String>,
    pub dxc_compile_ms: Option<f64>,
    pub bench_blob_kb: Option<u64>,
    pub worker_bench: Vec<WorkerBenchPoint>,
}

impl PipelineReport {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("cacheDir", opt_str(&self.cache_dir)),
            ("cachePresent", Json::Bool(self.cache_present)),
            ("totalDiscovered", Json::Num(self.total_discovered as f64)),
            ("uniqueKeys", Json::Num(self.unique_keys as f64)),
            ("duplicateRequests", Json::Num(self.duplicate_requests as f64)),
            ("graphicsPipelines", Json::Num(self.graphics_pipelines as f64)),
            ("meshPipelines", Json::Num(self.mesh_pipelines as f64)),
            ("computePipelines", Json::Num(self.compute_pipelines as f64)),
            ("otherPipelines", Json::Num(self.other_pipelines as f64)),
            ("requiredDrawnOrCompute", Json::Num(self.required_drawn_or_compute as f64)),
            ("speculativeUnused", Json::Num(self.speculative_unused as f64)),
            ("canonicalDedupCandidates", Json::Num(self.canonical_dedup_candidates as f64)),
            ("quadVariants", Json::Num(self.quad_variants as f64)),
            ("warmManifestEntries", Json::Num(self.warm_manifest_entries as f64)),
            ("cachedBlobsCount", Json::Num(self.cached_blobs_count as f64)),
            ("cachedBlobsMb", Json::Num(self.cached_blobs_mb)),
            ("shaderCacheFiles", Json::Num(self.shader_cache_files as f64)),
            ("shaderCacheMb", Json::Num(self.shader_cache_mb)),
            ("logShaderTranslateMs", opt_f64(self.log_shader_translate_ms)),
            ("logPsoCompileMs", opt_f64(self.log_pso_compile_ms)),
            ("logCacheHits", opt_u64(self.log_cache_hits)),
            ("logCacheMisses", opt_u64(self.log_cache_misses)),
            ("logFailedPipelines", Json::Num(self.log_failed_pipelines as f64)),
            ("logMissingPipelines", Json::Num(self.log_missing_pipelines as f64)),
            ("logFirstUseStalls", Json::Num(self.log_first_use_stalls as f64)),
            ("logWorstStallMs", opt_f64(self.log_worst_stall_ms)),
            ("rootCause88497", Json::Str(self.root_cause_88497.clone())),
            (
                "dedupRecommendations",
                Json::Arr(self.dedup_recommendations.iter().cloned().map(Json::Str).collect()),
            ),
            ("isolatedBenchDir", opt_str(&self.isolated_bench_dir)),
            ("dxcCompileMs", opt_f64(self.dxc_compile_ms)),
            ("benchBlobKb", opt_u64(self.bench_blob_kb)),
            (
                "workerBench",
                Json::Arr(self.worker_bench.iter().map(WorkerBenchPoint::to_json).collect()),
            ),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct MemoryReport {
    pub physical_vram_mb: f64,
    pub dxgi_budget_mb: f64,
    pub dedicated_used_mb: f64,
    pub shared_used_mb: f64,
    pub sys_total_ram_mb: f64,
    pub sys_avail_ram_mb: f64,
    pub process_working_set_mb: f64,
    pub process_private_commit_mb: f64,
    pub cardmem_target_mb: f64,
    pub cardmem_compaction_mb: f64,
    pub stress_peak_used_mb: f64,
    pub stress_shared_spill_mb: f64,
    pub stress_frag_delta_mb: f64,
    pub stress_status: TestStatus,
    pub live_pressure_events: u64,
    pub live_max_pressure_level: u32,
    pub quality_reduction_detected: bool,
    pub quality_reduction_detail: String,
    pub leak_suspected: bool,
    pub detail: String,
}

impl MemoryReport {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("physicalVramMb", Json::Num(self.physical_vram_mb)),
            ("dxgiBudgetMb", Json::Num(self.dxgi_budget_mb)),
            ("dedicatedUsedMb", Json::Num(self.dedicated_used_mb)),
            ("sharedUsedMb", Json::Num(self.shared_used_mb)),
            ("sysTotalRamMb", Json::Num(self.sys_total_ram_mb)),
            ("sysAvailRamMb", Json::Num(self.sys_avail_ram_mb)),
            ("processWorkingSetMb", Json::Num(self.process_working_set_mb)),
            ("processPrivateCommitMb", Json::Num(self.process_private_commit_mb)),
            ("cardmemTargetMb", Json::Num(self.cardmem_target_mb)),
            ("cardmemCompactionMb", Json::Num(self.cardmem_compaction_mb)),
            ("stressPeakUsedMb", Json::Num(self.stress_peak_used_mb)),
            ("stressSharedSpillMb", Json::Num(self.stress_shared_spill_mb)),
            ("stressFragDeltaMb", Json::Num(self.stress_frag_delta_mb)),
            ("stressStatus", Json::Str(self.stress_status.as_str().into())),
            ("livePressureEvents", Json::Num(self.live_pressure_events as f64)),
            ("liveMaxPressureLevel", Json::Num(self.live_max_pressure_level as f64)),
            ("qualityReductionDetected", Json::Bool(self.quality_reduction_detected)),
            ("qualityReductionDetail", Json::Str(self.quality_reduction_detail.clone())),
            ("leakSuspected", Json::Bool(self.leak_suspected)),
            ("detail", Json::Str(self.detail.clone())),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct ToolAvailability {
    pub name: String,
    pub available: bool,
    pub path: Option<String>,
    pub command_hint: String,
}

impl ToolAvailability {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("name", Json::Str(self.name.clone())),
            ("available", Json::Bool(self.available)),
            ("path", opt_str(&self.path)),
            ("commandHint", Json::Str(self.command_hint.clone())),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct PresentMonValidation {
    pub valid: bool,
    pub schema_version: String,
    pub selected_process: Option<String>,
    pub selected_pid: Option<u64>,
    pub selected_swapchain: Option<String>,
    pub swapchains_seen: Vec<String>,
    pub dropped_frames: usize,
    pub generated_frames_excluded: usize,
    pub warnings: Vec<String>,
}

impl PresentMonValidation {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("valid", Json::Bool(self.valid)),
            ("schemaVersion", Json::Str(self.schema_version.clone())),
            ("selectedProcess", opt_str(&self.selected_process)),
            ("selectedPid", opt_u64(self.selected_pid)),
            ("selectedSwapchain", opt_str(&self.selected_swapchain)),
            (
                "swapchainsSeen",
                Json::Arr(self.swapchains_seen.iter().cloned().map(Json::Str).collect()),
            ),
            ("droppedFrames", Json::Num(self.dropped_frames as f64)),
            ("generatedFramesExcluded", Json::Num(self.generated_frames_excluded as f64)),
            (
                "warnings",
                Json::Arr(self.warnings.iter().cloned().map(Json::Str).collect()),
            ),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct CategoryPerfSummary {
    pub category: String,
    pub exclude_from_world: bool,
    pub sample_count: usize,
    pub is_per_frame: bool,
    pub rendered_fps: Option<f64>,
    pub presented_fps: Option<f64>,
    pub displayed_fps: Option<f64>,
    pub generated_fps: Option<f64>,
    pub avg_frame_ms: Option<f64>,
    pub cpu_frame_ms: Option<f64>,
    pub gpu_frame_ms: Option<f64>,
    pub low_1_pct_fps: Option<f64>,
    pub p95_frame_ms: Option<f64>,
    pub p99_frame_ms: Option<f64>,
    pub over_33_33_ms_pct: Option<f64>,
}

impl CategoryPerfSummary {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("category", Json::Str(self.category.clone())),
            ("excludeFromWorld", Json::Bool(self.exclude_from_world)),
            ("sampleCount", Json::Num(self.sample_count as f64)),
            ("isPerFrame", Json::Bool(self.is_per_frame)),
            ("renderedFps", opt_f64(self.rendered_fps)),
            ("presentedFps", opt_f64(self.presented_fps)),
            ("displayedFps", opt_f64(self.displayed_fps)),
            ("generatedFps", opt_f64(self.generated_fps)),
            ("avgFrameMs", opt_f64(self.avg_frame_ms)),
            ("cpuFrameMs", opt_f64(self.cpu_frame_ms)),
            ("gpuFrameMs", opt_f64(self.gpu_frame_ms)),
            ("low1PctFps", opt_f64(self.low_1_pct_fps)),
            ("p95FrameMs", opt_f64(self.p95_frame_ms)),
            ("p99FrameMs", opt_f64(self.p99_frame_ms)),
            ("over3333MsPct", opt_f64(self.over_33_33_ms_pct)),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct GpuPassTiming {
    pub name: String,
    pub queue: String,
    pub avg_ms: f64,
    pub stretches_per_frame: f64,
    pub longest_ms: f64,
    pub is_rt: bool,
}

impl GpuPassTiming {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("name", Json::Str(self.name.clone())),
            ("queue", Json::Str(self.queue.clone())),
            ("avgMs", Json::Num(self.avg_ms)),
            ("stretchesPerFrame", Json::Num(self.stretches_per_frame)),
            ("longestMs", Json::Num(self.longest_ms)),
            ("isRt", Json::Bool(self.is_rt)),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct BottleneckEntry {
    pub rank: usize,
    pub category: String,
    pub measured_ms: f64,
    pub pct_of_33ms_budget: f64,
    pub evidence: String,
    pub explanation: String,
}

impl BottleneckEntry {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("rank", Json::Num(self.rank as f64)),
            ("category", Json::Str(self.category.clone())),
            ("measuredMs", Json::Num(self.measured_ms)),
            ("pctOf33msBudget", Json::Num(self.pct_of_33ms_budget)),
            ("evidence", Json::Str(self.evidence.clone())),
            ("explanation", Json::Str(self.explanation.clone())),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct PerformanceReport {
    pub source_kind: String,
    pub status: TestStatus,
    pub is_per_frame: bool,
    pub sample_count: usize,
    pub rendered_fps: Option<f64>,
    pub presented_fps: Option<f64>,
    pub displayed_fps: Option<f64>,
    pub generated_fps: Option<f64>,
    pub avg_frame_ms: Option<f64>,
    pub cpu_frame_ms: Option<f64>,
    pub cpu_prep_ms: Option<f64>,
    pub gpu_frame_ms: Option<f64>,
    pub gpu_busy_ms: Option<f64>,
    pub gpu_wait_ms: Option<f64>,
    pub frame_wait_ms: Option<f64>,
    pub low_1_pct_fps: Option<f64>,
    pub low_01_pct_fps: Option<f64>,
    pub p95_frame_ms: Option<f64>,
    pub p99_frame_ms: Option<f64>,
    pub over_33_33_ms_pct: Option<f64>,
    pub pipeline_wait_ms: Option<f64>,
    pub gpu_queue_stall_ms: Option<f64>,
    pub tex_upload_stall_ms: Option<f64>,
    pub rt_pass_ms: Option<f64>,
    pub present_sync_ms: Option<f64>,
    pub bottleneck: String,
    pub world_low_fps_diagnosis: String,
    pub presentmon_validation: Option<PresentMonValidation>,
    pub categories: Vec<CategoryPerfSummary>,
    pub world_only_summary: Option<CategoryPerfSummary>,
    pub gpu_passes: Vec<GpuPassTiming>,
    pub ranked_bottlenecks: Vec<BottleneckEntry>,
    pub synthetic_queue_frames: usize,
    pub synthetic_avg_submit_ms: f64,
    pub tools: Vec<ToolAvailability>,
    pub notes: String,
}

impl PerformanceReport {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("sourceKind", Json::Str(self.source_kind.clone())),
            ("status", Json::Str(self.status.as_str().into())),
            ("isPerFrame", Json::Bool(self.is_per_frame)),
            ("sampleCount", Json::Num(self.sample_count as f64)),
            ("renderedFps", opt_f64(self.rendered_fps)),
            ("presentedFps", opt_f64(self.presented_fps)),
            ("displayedFps", opt_f64(self.displayed_fps)),
            ("generatedFps", opt_f64(self.generated_fps)),
            ("avgFrameMs", opt_f64(self.avg_frame_ms)),
            ("cpuFrameMs", opt_f64(self.cpu_frame_ms)),
            ("cpuPrepMs", opt_f64(self.cpu_prep_ms)),
            ("gpuFrameMs", opt_f64(self.gpu_frame_ms)),
            ("gpuBusyMs", opt_f64(self.gpu_busy_ms)),
            ("gpuWaitMs", opt_f64(self.gpu_wait_ms)),
            ("frameWaitMs", opt_f64(self.frame_wait_ms)),
            ("low1PctFps", opt_f64(self.low_1_pct_fps)),
            ("low01PctFps", opt_f64(self.low_01_pct_fps)),
            ("p95FrameMs", opt_f64(self.p95_frame_ms)),
            ("p99FrameMs", opt_f64(self.p99_frame_ms)),
            ("over3333MsPct", opt_f64(self.over_33_33_ms_pct)),
            ("pipelineWaitMs", opt_f64(self.pipeline_wait_ms)),
            ("gpuQueueStallMs", opt_f64(self.gpu_queue_stall_ms)),
            ("texUploadStallMs", opt_f64(self.tex_upload_stall_ms)),
            ("rtPassMs", opt_f64(self.rt_pass_ms)),
            ("presentSyncMs", opt_f64(self.present_sync_ms)),
            ("bottleneck", Json::Str(self.bottleneck.clone())),
            ("worldLowFpsDiagnosis", Json::Str(self.world_low_fps_diagnosis.clone())),
            (
                "presentmonValidation",
                self.presentmon_validation
                    .as_ref()
                    .map_or(Json::Null, PresentMonValidation::to_json),
            ),
            (
                "categories",
                Json::Arr(self.categories.iter().map(CategoryPerfSummary::to_json).collect()),
            ),
            (
                "worldOnlySummary",
                self.world_only_summary
                    .as_ref()
                    .map_or(Json::Null, CategoryPerfSummary::to_json),
            ),
            (
                "gpuPasses",
                Json::Arr(self.gpu_passes.iter().map(GpuPassTiming::to_json).collect()),
            ),
            (
                "rankedBottlenecks",
                Json::Arr(self.ranked_bottlenecks.iter().map(BottleneckEntry::to_json).collect()),
            ),
            ("syntheticQueueFrames", Json::Num(self.synthetic_queue_frames as f64)),
            ("syntheticAvgSubmitMs", Json::Num(self.synthetic_avg_submit_ms)),
            (
                "syntheticHardwareSanity",
                Json::obj(vec![
                    ("note", Json::Str("Empty D3D12 queue+fence sanity test only — NOT gameplay FPS".into())),
                    ("frames", Json::Num(self.synthetic_queue_frames as f64)),
                    ("avgSubmitMs", Json::Num(self.synthetic_avg_submit_ms)),
                ]),
            ),
            (
                "tools",
                Json::Arr(self.tools.iter().map(ToolAvailability::to_json).collect()),
            ),
            ("notes", Json::Str(self.notes.clone())),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct ImageCompareReport {
    pub reference_path: String,
    pub capture_path: String,
    pub ref_width: u32,
    pub ref_height: u32,
    pub cap_width: u32,
    pub cap_height: u32,
    pub condition_mismatch: bool,
    pub mismatch_reasons: Vec<String>,
    pub mean_pixel_diff: Option<f64>,
    pub max_pixel_diff: Option<u8>,
    pub psnr_db: Option<f64>,
    pub ssim: Option<f64>,
    pub ms_ssim: Option<f64>,
    pub lpips: Option<f64>,
    pub histogram_similarity: Option<f64>,
    pub edge_similarity: Option<f64>,
    pub capture_black_frame: bool,
    pub capture_vertical_striping: f64,
    pub capture_horizontal_banding: f64,
    pub heatmap_path: Option<String>,
}

impl ImageCompareReport {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("referencePath", Json::Str(self.reference_path.clone())),
            ("capturePath", Json::Str(self.capture_path.clone())),
            ("refWidth", Json::Num(self.ref_width as f64)),
            ("refHeight", Json::Num(self.ref_height as f64)),
            ("capWidth", Json::Num(self.cap_width as f64)),
            ("capHeight", Json::Num(self.cap_height as f64)),
            ("conditionMismatch", Json::Bool(self.condition_mismatch)),
            (
                "mismatchReasons",
                Json::Arr(self.mismatch_reasons.iter().cloned().map(Json::Str).collect()),
            ),
            ("meanPixelDiff", opt_f64(self.mean_pixel_diff)),
            (
                "maxPixelDiff",
                self.max_pixel_diff.map_or(Json::Null, |v| Json::Num(f64::from(v))),
            ),
            ("psnrDb", opt_f64(self.psnr_db)),
            ("ssim", opt_f64(self.ssim)),
            ("msSsim", opt_f64(self.ms_ssim)),
            ("lpips", opt_f64(self.lpips)),
            ("histogramSimilarity", opt_f64(self.histogram_similarity)),
            ("edgeSimilarity", opt_f64(self.edge_similarity)),
            ("captureBlackFrame", Json::Bool(self.capture_black_frame)),
            ("captureVerticalStriping", Json::Num(self.capture_vertical_striping)),
            ("captureHorizontalBanding", Json::Num(self.capture_horizontal_banding)),
            ("heatmapPath", opt_str(&self.heatmap_path)),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct MatrixCell {
    pub id: String,
    pub resolution: String,
    pub console_profile: String,
    pub rt: String,
    pub reconstruction: String,
    pub frame_gen: String,
    pub cache_state: String,
    pub status: TestStatus,
    pub isolated_data_dir: String,
    pub isolated_cache_dir: String,
    pub rendered_fps: Option<f64>,
    pub frame_ms: Option<f64>,
    pub vram_used_mb: Option<f64>,
    pub detail: String,
}

impl MatrixCell {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("id", Json::Str(self.id.clone())),
            ("resolution", Json::Str(self.resolution.clone())),
            ("consoleProfile", Json::Str(self.console_profile.clone())),
            ("rt", Json::Str(self.rt.clone())),
            ("reconstruction", Json::Str(self.reconstruction.clone())),
            ("frameGen", Json::Str(self.frame_gen.clone())),
            ("cacheState", Json::Str(self.cache_state.clone())),
            ("status", Json::Str(self.status.as_str().into())),
            ("isolatedDataDir", Json::Str(self.isolated_data_dir.clone())),
            ("isolatedCacheDir", Json::Str(self.isolated_cache_dir.clone())),
            ("renderedFps", opt_f64(self.rendered_fps)),
            ("frameMs", opt_f64(self.frame_ms)),
            ("vramUsedMb", opt_f64(self.vram_used_mb)),
            ("detail", Json::Str(self.detail.clone())),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct MatrixReport {
    pub executed: bool,
    pub total_cells: usize,
    pub cells: Vec<MatrixCell>,
}

impl MatrixReport {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("executed", Json::Bool(self.executed)),
            ("totalCells", Json::Num(self.total_cells as f64)),
            ("cells", Json::Arr(self.cells.iter().map(MatrixCell::to_json).collect())),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct MetricDelta {
    pub category: String,
    pub metric: String,
    pub baseline: String,
    pub candidate: String,
    pub delta: String,
    pub verdict: String, // "regression" | "improvement" | "unchanged" | "unverified"
}

impl MetricDelta {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("category", Json::Str(self.category.clone())),
            ("metric", Json::Str(self.metric.clone())),
            ("baseline", Json::Str(self.baseline.clone())),
            ("candidate", Json::Str(self.candidate.clone())),
            ("delta", Json::Str(self.delta.clone())),
            ("verdict", Json::Str(self.verdict.clone())),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct BuildDiffReport {
    pub baseline_path: String,
    pub candidate_path: String,
    pub baseline_commit: String,
    pub candidate_commit: String,
    pub baseline_driver: String,
    pub candidate_driver: String,
    pub overall_verdict: String, // "PASS" | "REGRESSION" | "NEEDS_REVIEW"
    pub regressions: usize,
    pub improvements: usize,
    pub deltas: Vec<MetricDelta>,
}

impl BuildDiffReport {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("baselinePath", Json::Str(self.baseline_path.clone())),
            ("candidatePath", Json::Str(self.candidate_path.clone())),
            ("baselineCommit", Json::Str(self.baseline_commit.clone())),
            ("candidateCommit", Json::Str(self.candidate_commit.clone())),
            ("baselineDriver", Json::Str(self.baseline_driver.clone())),
            ("candidateDriver", Json::Str(self.candidate_driver.clone())),
            ("overallVerdict", Json::Str(self.overall_verdict.clone())),
            ("regressions", Json::Num(self.regressions as f64)),
            ("improvements", Json::Num(self.improvements as f64)),
            ("deltas", Json::Arr(self.deltas.iter().map(MetricDelta::to_json).collect())),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct ValidatorReport {
    pub schema_version: u32,
    pub run_id: String,
    pub mode: ValidatorMode,
    pub host: HostProvenance,
    pub profiles: Vec<ReferenceProfile>,
    pub graphics: GraphicsReport,
    pub ray_tracing: RayTracingReport,
    pub pipelines: PipelineReport,
    pub memory: MemoryReport,
    pub performance: PerformanceReport,
    pub image_comparison: Option<ImageCompareReport>,
    pub matrix: Option<MatrixReport>,
    pub untested_areas: Vec<String>,
}

impl ValidatorReport {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("schemaVersion", Json::Num(f64::from(self.schema_version))),
            ("runId", Json::Str(self.run_id.clone())),
            ("mode", Json::Str(self.mode.as_str().into())),
            ("host", self.host.to_json()),
            (
                "profiles",
                Json::Arr(self.profiles.iter().map(ReferenceProfile::to_json).collect()),
            ),
            ("graphics", self.graphics.to_json()),
            ("rayTracing", self.ray_tracing.to_json()),
            ("pipelines", self.pipelines.to_json()),
            ("memory", self.memory.to_json()),
            ("performance", self.performance.to_json()),
            (
                "imageComparison",
                self.image_comparison
                    .as_ref()
                    .map_or(Json::Null, ImageCompareReport::to_json),
            ),
            (
                "matrix",
                self.matrix.as_ref().map_or(Json::Null, MatrixReport::to_json),
            ),
            (
                "untestedAreas",
                Json::Arr(self.untested_areas.iter().cloned().map(Json::Str).collect()),
            ),
        ])
    }
}
