use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::Instant;

use luffy_gpu_check::d3d::GpuCtx;

use crate::discover;
use crate::json::Json;
use crate::model::{
    BottleneckEntry, CategoryPerfSummary, GpuPassTiming, MemoryReport, PerformanceReport,
    PipelineReport, PresentMonValidation, TestStatus, ToolAvailability,
};

#[derive(Debug, Clone)]
pub struct TimelineMarker {
    pub ts_ms: f64,
    pub category: String,
    pub source: String,
}

#[derive(Debug, Clone)]
struct FrameSample {
    rel_ms: f64,
    abs_ms: Option<f64>,
    category: Option<String>,
    dt_ms: f64,
    present_interval_ms: f64,
    display_interval_ms: Option<f64>,
    cpu_busy_ms: Option<f64>,
    cpu_prep_ms: Option<f64>,
    gpu_busy_ms: Option<f64>,
    gpu_wait_ms: Option<f64>,
    pso_wait_ms: Option<f64>,
    tex_copy_ms: Option<f64>,
    frame_wait_ms: Option<f64>,
    present_sync_ms: Option<f64>,
    is_generated: bool,
    fg_mult: u32,
}

#[derive(Default)]
pub(crate) struct JsonlParsed {
    samples: Vec<FrameSample>,
    markers: Vec<TimelineMarker>,
    gpu_passes: Vec<GpuPassTiming>,
    gfx_gpu_ms: Option<f64>,
    compute_gpu_ms: Option<f64>,
    rt_gpu_ms: Option<f64>,
    window_fps: Vec<f64>,
    window_frame_ms: Vec<f64>,
    window_cpu_ms: Vec<f64>,
    window_gpu_wait_ms: Vec<f64>,
    window_copy_ms: Vec<f64>,
    pso_stalls_ms: Vec<f64>,
}

pub fn run_all(
    ctx: &GpuCtx,
    presentmon_csv: Option<&Path>,
    runtime_log: Option<&Path>,
    validator_jsonl: Option<&Path>,
    markers_path: Option<&Path>,
    synthetic_frames: usize,
) -> PerformanceReport {
    let tools = detect_tools();
    let (synth_frames, synth_avg_ms) = measure_synthetic_queue_pacing(ctx, synthetic_frames.max(10));

    let mut external_markers = markers_path
        .and_then(|p| load_markers_file(p).ok())
        .unwrap_or_default();

    let jsonl_data = validator_jsonl.and_then(|p| parse_validator_jsonl_raw(p).ok());
    if let Some(ref j) = jsonl_data {
        external_markers.extend(j.markers.clone());
    }
    external_markers.sort_by(|a, b| a.ts_ms.total_cmp(&b.ts_ms));

    // Prefer genuine PresentMon per-frame CSV fused with JSONL GPU pass/stall telemetry
    if let Some(csv) = presentmon_csv {
        match parse_presentmon_csv(csv, &external_markers, jsonl_data.as_ref()) {
            Ok(mut rep) => {
                rep.synthetic_queue_frames = synth_frames;
                rep.synthetic_avg_submit_ms = synth_avg_ms;
                rep.tools = tools;
                return rep;
            }
            Err(err) => {
                if jsonl_data.is_none() && runtime_log.is_none() {
                    let mut rep = empty_unverified(synth_frames, synth_avg_ms, tools);
                    rep.status = TestStatus::Fail;
                    rep.bottleneck = format!("PresentMon CSV incompatible/invalid: {err}");
                    rep.notes = format!("PresentMon validation failed for {}: {err}", csv.display());
                    return rep;
                }
            }
        }
    }

    // Second best: per-frame `frame_sample` telemetry from LARP_VALIDATOR_LOG JSONL
    if let Some(j) = jsonl_data {
        if !j.samples.is_empty() {
            let mut rep = build_report_from_samples(
                format!(
                    "Luffy Per-Frame Telemetry JSONL ({})",
                    validator_jsonl.map_or_else(String::new, |p| p.display().to_string())
                ),
                j.samples,
                &external_markers,
                j.gpu_passes,
                j.gfx_gpu_ms,
                j.compute_gpu_ms,
                j.rt_gpu_ms,
                &j.pso_stalls_ms,
                None,
                format!(
                    "Computed per-frame distributions from native runtime `frame_sample` JSONL and {} PSO stall events.",
                    j.pso_stalls_ms.len()
                ),
            );
            rep.synthetic_queue_frames = synth_frames;
            rep.synthetic_avg_submit_ms = synth_avg_ms;
            rep.tools = tools;
            return rep;
        }
        // Explicitly do NOT compute per-frame percentiles from 1-second averaged windows!
        if !j.window_frame_ms.is_empty() {
            let mut rep = build_averaged_window_report(
                format!(
                    "Luffy 1s Averaged Windows JSONL ({})",
                    validator_jsonl.map_or_else(String::new, |p| p.display().to_string())
                ),
                &j.window_frame_ms,
                &j.window_cpu_ms,
                &j.window_gpu_wait_ms,
                &j.window_copy_ms,
                &j.pso_stalls_ms,
                j.gpu_passes,
                j.rt_gpu_ms,
            );
            rep.synthetic_queue_frames = synth_frames;
            rep.synthetic_avg_submit_ms = synth_avg_ms;
            rep.tools = tools;
            return rep;
        }
    }

    // Coarse runtime log fallback: NEVER computes P95/P99/1% low from 1-second lines
    if let Some(log) = runtime_log
        && let Ok(mut rep) = parse_runtime_log_coarse(log)
    {
        rep.synthetic_queue_frames = synth_frames;
        rep.synthetic_avg_submit_ms = synth_avg_ms;
        rep.tools = tools;
        return rep;
    }

    empty_unverified(synth_frames, synth_avg_ms, tools)
}

fn empty_unverified(synth_frames: usize, synth_avg_ms: f64, tools: Vec<ToolAvailability>) -> PerformanceReport {
    PerformanceReport {
        source_kind: "None (Standalone Hardware Queue Sanity Only)".into(),
        status: TestStatus::Unverified,
        is_per_frame: false,
        sample_count: 0,
        rendered_fps: None,
        presented_fps: None,
        displayed_fps: None,
        generated_fps: None,
        avg_frame_ms: None,
        cpu_frame_ms: None,
        cpu_prep_ms: None,
        gpu_frame_ms: None,
        gpu_busy_ms: None,
        gpu_wait_ms: None,
        frame_wait_ms: None,
        low_1_pct_fps: None,
        low_01_pct_fps: None,
        p95_frame_ms: None,
        p99_frame_ms: None,
        over_33_33_ms_pct: None,
        pipeline_wait_ms: None,
        gpu_queue_stall_ms: None,
        tex_upload_stall_ms: None,
        rt_pass_ms: None,
        present_sync_ms: None,
        bottleneck: "Unverified (no live gameplay PresentMon CSV or per-frame validator telemetry provided)".into(),
        world_low_fps_diagnosis: "Unverified: start Auto Capture or load a PresentMon CSV + Validator JSONL to rank actual world bottlenecks.".into(),
        presentmon_validation: None,
        categories: Vec::new(),
        world_only_summary: None,
        gpu_passes: Vec::new(),
        ranked_bottlenecks: Vec::new(),
        synthetic_queue_frames: synth_frames,
        synthetic_avg_submit_ms: synth_avg_ms,
        tools,
        notes: format!(
            "Standalone D3D12 empty queue+fence sanity test ran {synth_frames} submits ({synth_avg_ms:.3} ms/submit). \
             This sanity check is NEVER reported or used as gameplay FPS."
        ),
    }
}

pub fn enrich_bottlenecks_with_context(
    perf: &mut PerformanceReport,
    mem: &MemoryReport,
    pipes: &PipelineReport,
) {
    let mut ranked = Vec::new();
    let target = 33.333f64;

    if let Some(rt) = perf.rt_pass_ms
        && rt > 0.05
    {
        ranked.push(BottleneckEntry {
            rank: 0,
            category: "Ray Tracing / BVH Walkers".into(),
            measured_ms: rt,
            pct_of_33ms_budget: rt * 100.0 / target,
            evidence: "cardzones D3D12 QueryHeap BVH/RayQuery shader sums".into(),
            explanation: "Active DXR/inline RayQuery shaders (ScreenProbes, VBuffer, ShadowTrace).".into(),
        });
    }
    if let Some(gpu_b) = perf.gpu_busy_ms.or(perf.gpu_frame_ms)
        && gpu_b > 0.05
    {
        let non_rt = (gpu_b - perf.rt_pass_ms.unwrap_or(0.0)).max(0.0);
        ranked.push(BottleneckEntry {
            rank: 0,
            category: "GPU Shading & Raster Passes (Non-RT)".into(),
            measured_ms: non_rt,
            pct_of_33ms_budget: non_rt * 100.0 / target,
            evidence: "PresentMon GPUBusy / QueryHeap Graphics+Compute total minus RT passes".into(),
            explanation: "Raster geometry, lighting, volumetrics, post-processing and TAAU reconstruction cost.".into(),
        });
    }
    if let Some(pso) = perf.pipeline_wait_ms
        && pso > 0.01
    {
        // Amortize sparse PSO stalls across observed frames when sample_count > stalls so rare hitches don't outrank steady bottlenecks
        let stall_count = pipes.log_first_use_stalls.max(1) as f64;
        let frames = perf.sample_count.max(1) as f64;
        let amortized_ms = if perf.is_per_frame && frames > stall_count {
            (pso * stall_count / frames).max(pso.min(1.0))
        } else if frames > 50.0 {
            (pso * stall_count / frames).max(0.05)
        } else {
            pso
        };
        ranked.push(BottleneckEntry {
            rank: 0,
            category: "Shader / PSO Compilation Stalls".into(),
            measured_ms: amortized_ms,
            pct_of_33ms_budget: amortized_ms * 100.0 / target,
            evidence: format!(
                "{} first-use stalls (avg spike {:.1} ms, amortized {:.2} ms/f)",
                pipes.log_first_use_stalls,
                pipes.log_worst_stall_ms.unwrap_or(pso),
                amortized_ms
            ),
            explanation: "Unwarmed CreatePipelineState stalls on draw/dispatch blocking submission.".into(),
        });
    }
    if mem.live_max_pressure_level >= 2 || mem.shared_used_mb > 256.0 {
        // Reflect high VRAM overcommit / CardMem compaction overhead proportionally against queue wait/copy cost
        let pressure_penalty_ms = perf
            .gpu_queue_stall_ms
            .or(perf.gpu_wait_ms)
            .unwrap_or(0.0)
            .mul_add(0.45, perf.tex_upload_stall_ms.unwrap_or(0.0))
            .max(1.0);
        ranked.push(BottleneckEntry {
            rank: 0,
            category: "VRAM Overcommit & CardMem Residency Pressure".into(),
            measured_ms: pressure_penalty_ms,
            pct_of_33ms_budget: pressure_penalty_ms * 100.0 / target,
            evidence: format!(
                "Pressure level {} ({} events) | Dedicated {:.0}/{:.0} MiB | Shared spill {:.0} MiB",
                mem.live_max_pressure_level, mem.live_pressure_events, mem.dedicated_used_mb, mem.dxgi_budget_mb, mem.shared_used_mb
            ),
            explanation: "8 GB VRAM saturation triggers CardMem eviction, compaction copies and PCIe shared-memory paging.".into(),
        });
    }
    if let Some(gw) = perf.gpu_queue_stall_ms.or(perf.gpu_wait_ms)
        && gw > 0.05
    {
        ranked.push(BottleneckEntry {
            rank: 0,
            category: "GPU Queue Wait & Synchronization".into(),
            measured_ms: gw,
            pct_of_33ms_budget: gw * 100.0 / target,
            evidence: "HITCH_GPU_WAIT / swapchain queue wait intervals".into(),
            explanation: "Submission or fence synchronization stalling before next frame work starts.".into(),
        });
    }
    if let Some(fw) = perf.frame_wait_ms
        && fw > 0.05
    {
        ranked.push(BottleneckEntry {
            rank: 0,
            category: "Swapchain / Present Frame Wait".into(),
            measured_ms: fw,
            pct_of_33ms_budget: fw * 100.0 / target,
            evidence: "HITCH_FRAME_WAIT + Present() pacing delay".into(),
            explanation: "Time blocked waiting for swapchain backbuffer availability or compositor sync.".into(),
        });
    }
    if let Some(prep) = perf.cpu_prep_ms.or(perf.cpu_frame_ms)
        && prep > 0.05
    {
        ranked.push(BottleneckEntry {
            rank: 0,
            category: "CPU Submission & Command Recording".into(),
            measured_ms: prep,
            pct_of_33ms_budget: prep * 100.0 / target,
            evidence: "PresentMon CPUBusy / HITCH_PREP+PRE_PREP".into(),
            explanation: "CPU-side command list translation, descriptor table staging, and draw submission overhead.".into(),
        });
    }
    if let Some(tex) = perf.tex_upload_stall_ms
        && tex > 0.05
    {
        ranked.push(BottleneckEntry {
            rank: 0,
            category: "Texture Streaming & Copy Queue Transfers".into(),
            measured_ms: tex,
            pct_of_33ms_budget: tex * 100.0 / target,
            evidence: format!(
                "copies/copyback {:.2} ms/f | VRAM {:.0}/{:.0} MiB (shared {:.0} MiB, pressure events {})",
                tex, mem.dedicated_used_mb, mem.dxgi_budget_mb, mem.shared_used_mb, mem.live_pressure_events
            ),
            explanation: "Resource upload/detile copies and VRAM residency pressure under 8 GB budget.".into(),
        });
    }

    // Also include top 3 individual measured GPU passes if presentmon didn't split GPU time
    for pass in perf.gpu_passes.iter().take(3) {
        if pass.avg_ms > 0.5 && !ranked.iter().any(|r| r.category.contains(&pass.name)) {
            ranked.push(BottleneckEntry {
                rank: 0,
                category: format!("GPU Pass: {}", pass.name),
                measured_ms: pass.avg_ms,
                pct_of_33ms_budget: pass.avg_ms * 100.0 / target,
                evidence: format!("{} queue, {:.1} stretches/f, max {:.2} ms", pass.queue, pass.stretches_per_frame, pass.longest_ms),
                explanation: if pass.is_rt {
                    "Measured DXR / BVH shader pass inside D3D12 QueryHeap.".into()
                } else {
                    "Measured heavyweight shader/render pass inside D3D12 QueryHeap.".into()
                },
            });
        }
    }

    ranked.sort_by(|a, b| b.measured_ms.total_cmp(&a.measured_ms));
    for (i, item) in ranked.iter_mut().enumerate() {
        item.rank = i + 1;
    }

    let world_fps = perf
        .world_only_summary
        .as_ref()
        .and_then(|w| w.rendered_fps)
        .or(perf.rendered_fps);
    let world_ms = perf
        .world_only_summary
        .as_ref()
        .and_then(|w| w.avg_frame_ms)
        .or(perf.avg_frame_ms);

    perf.world_low_fps_diagnosis = match (world_fps, world_ms, ranked.first()) {
        (Some(fps), Some(ms), Some(top)) if fps < 25.0 => {
            let pressure_note = if mem.shared_used_mb > 256.0 || mem.live_pressure_events > 0 {
                format!(
                    " Secondary VRAM spillover detected ({:.0} MiB shared RAM spill, {} CardMem pressure events).",
                    mem.shared_used_mb, mem.live_pressure_events
                )
            } else {
                String::new()
            };
            format!(
                "World FPS measured {:.1} FPS ({:.1} ms/frame vs 33.33 ms budget). Primary bottleneck #1: {} at {:.2} ms/frame ({:.1}% of 30 FPS budget).{pressure_note}",
                fps, ms, top.category, top.measured_ms, top.pct_of_33ms_budget
            )
        }
        (Some(fps), Some(ms), _) if fps < 29.0 => format!(
            "World FPS measured {:.1} FPS ({:.1} ms/frame — below 30 FPS target); inspect ranked bottleneck list above.",
            fps, ms
        ),
        (Some(fps), Some(ms), _) => format!(
            "World FPS measured {:.1} FPS ({:.1} ms/frame — meets 30 FPS / 33.33 ms budget).",
            fps, ms
        ),
        _ => "Unverified: no per-frame world gameplay trace supplied yet; run Auto Capture during walking/driving/combat.".into(),
    };
    perf.ranked_bottlenecks = ranked;
}

pub fn detect_tools() -> Vec<ToolAvailability> {
    let local_app = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from);
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(std::path::PathBuf::from));
    let (pmon, pmon_kind) = discover::find_presentmon(exe_dir.as_deref(), local_app.as_deref());
    let pix = find_any(&["WinPixGpuCapturer.dll", "PIX.exe"], &[r"C:\Program Files\Microsoft PIX"]);
    let nsight = find_any(&["nsys.exe", "ncu.exe", "ngfx-ui.exe"], &[
        r"C:\Program Files\NVIDIA Corporation\Nsight Systems",
        r"C:\Program Files\NVIDIA Corporation\Nsight Graphics",
    ]);
    vec![
        ToolAvailability {
            name: "PresentMon".into(),
            available: pmon.is_some(),
            path: pmon.map(|p| p.display().to_string()),
            command_hint: format!("{pmon_kind}: PresentMon --process_name Luffy.exe --v2_metrics --output_file presentmon.csv --terminate_on_proc_exit"),
        },
        ToolAvailability {
            name: "Microsoft PIX".into(),
            available: pix.is_some(),
            path: pix,
            command_hint: "Launch Luffy.exe under PIX GPU Capture with isolated blobs-pix cache".into(),
        },
        ToolAvailability {
            name: "NVIDIA Nsight".into(),
            available: nsight.is_some(),
            path: nsight,
            command_hint: "nsys profile -o luffy_trace Luffy.exe run ... (or ngfx-ui.exe D3D12 Frame Debugger)".into(),
        },
        ToolAvailability {
            name: "DXC Compiler".into(),
            available: luffy_gpu_check::d3d::find_dxc().is_ok_and(|p| p.exists() || which(&p.to_string_lossy()).is_some()),
            path: luffy_gpu_check::d3d::find_dxc().ok().map(|p| p.display().to_string()),
            command_hint: "Windows Kits DXC shader compiler".into(),
        },
    ]
}

fn find_any(names: &[&str], roots: &[&str]) -> Option<String> {
    for n in names {
        if let Some(p) = which(n) {
            return Some(p.display().to_string());
        }
    }
    for r in roots {
        let base = Path::new(r);
        if !base.is_dir() {
            continue;
        }
        if let Ok(entries) = std::fs::read_dir(base) {
            for e in entries.flatten() {
                for n in names {
                    let cand = e.path().join(n);
                    if cand.is_file() {
                        return Some(cand.display().to_string());
                    }
                    let direct = base.join(n);
                    if direct.is_file() {
                        return Some(direct.display().to_string());
                    }
                }
            }
        }
    }
    None
}

fn which(exe: &str) -> Option<std::path::PathBuf> {
    let p = Path::new(exe);
    if p.is_file() {
        return Some(p.to_path_buf());
    }
    let path_env = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_env) {
        let c = dir.join(exe);
        if c.is_file() {
            return Some(c);
        }
    }
    None
}

fn measure_synthetic_queue_pacing(ctx: &GpuCtx, frames: usize) -> (usize, f64) {
    let t0 = Instant::now();
    let mut done = 0usize;
    for _ in 0..frames {
        if ctx.begin().is_ok() && ctx.submit_and_wait().is_ok() {
            done += 1;
        } else {
            break;
        }
    }
    let avg = t0.elapsed().as_secs_f64() * 1000.0 / done.max(1) as f64;
    (done, avg)
}

pub fn load_markers_file(path: &Path) -> anyhow::Result<Vec<TimelineMarker>> {
    let text = std::fs::read_to_string(path)?;
    let val = Json::parse(&text)?;
    let arr = val
        .get("markers")
        .and_then(Json::as_arr)
        .or_else(|| val.as_arr())
        .ok_or_else(|| anyhow::anyhow!("Invalid markers JSON"))?;
    let mut out = Vec::new();
    for item in arr {
        if let Some(ts) = item.get("ts_ms").or_else(|| item.get("tsMs")).and_then(Json::as_f64)
            && let Some(cat) = item.get("state").or_else(|| item.get("category")).and_then(Json::as_str)
        {
            out.push(TimelineMarker {
                ts_ms: ts,
                category: normalize_category(cat),
                source: item
                    .get("source")
                    .and_then(Json::as_str)
                    .unwrap_or("manual")
                    .to_owned(),
            });
        }
    }
    out.sort_by(|a, b| a.ts_ms.total_cmp(&b.ts_ms));
    Ok(out)
}

fn normalize_category(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "startup" | "boot" => "startup".into(),
        "pipeline" | "pipeline_compilation" | "shader_compile" => "pipeline_compilation".into(),
        "loading" | "loading_screen" | "loading_screens" => "loading_screens".into(),
        "menu" | "menus" | "pause" => "menus".into(),
        "cutscene" | "cutscenes" => "cutscenes".into(),
        "walk" | "walking" | "on_foot" => "walking".into(),
        "drive" | "driving" | "vehicle" => "driving".into(),
        "combat" | "action" => "combat".into(),
        "dense" | "dense_city" | "dense_world" | "city" => "dense_world".into(),
        _ => "world_gameplay".into(),
    }
}

fn is_excluded_from_world(cat: &str) -> bool {
    matches!(
        cat,
        "startup" | "pipeline_compilation" | "loading_screens" | "menus"
    )
}

pub fn parse_presentmon_csv(
    path: &Path,
    markers: &[TimelineMarker],
    jsonl: Option<&JsonlParsed>,
) -> anyhow::Result<PerformanceReport> {
    let text = std::fs::read_to_string(path)?;
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header = lines.next().ok_or_else(|| anyhow::anyhow!("Empty PresentMon CSV"))?;
    let sep = if header.contains(',') { ',' } else if header.contains(';') { ';' } else { ',' };
    let cols: Vec<&str> = header.split(sep).map(|s| s.trim().trim_matches('"')).collect();
    let find_col = |cands: &[&str]| {
        cols.iter()
            .position(|h| cands.iter().any(|c| h.eq_ignore_ascii_case(c)))
    };

    let idx_presents = find_col(&["MsBetweenPresents", "FrameTime"])
        .ok_or_else(|| anyhow::anyhow!("PresentMon CSV missing MsBetweenPresents / FrameTime column"))?;
    let schema_version = if find_col(&["GPUBusy", "CPUBusy", "FrameTime"]).is_some() {
        "PresentMon v2".to_owned()
    } else {
        "PresentMon v1".to_owned()
    };

    let idx_app = find_col(&["Application"]);
    let idx_pid = find_col(&["ProcessID"]);
    let idx_sc = find_col(&["SwapChainAddress", "SwapChain"]);
    let idx_display = find_col(&["MsBetweenDisplayChange"]);
    let idx_disp_time = find_col(&["DisplayedTime", "MsUntilDisplayed"]);
    let idx_gpu_busy = find_col(&["GPUBusy", "MsGPUActive", "GpuTime", "GPUTime"]);
    let idx_gpu_wait = find_col(&["GPUWait", "MsGPUWait"]);
    let idx_cpu_busy = find_col(&["CPUBusy", "MsCPUBusy", "CpuTime"]);
    let idx_present_api = find_col(&["MsInPresentAPI", "PresentAPITime"]);
    let idx_dropped = find_col(&["Dropped"]);
    let idx_frame_type = find_col(&["FrameType"]);
    let idx_time_sec = find_col(&["TimeInSeconds", "CPUStartTime", "Time"]);

    #[derive(Default)]
    struct SwapGroup {
        app: String,
        pid: Option<u64>,
        swapchain: String,
        rows: Vec<FrameSample>,
        dropped: usize,
        generated: usize,
        gpu_busy_sum: f64,
        prio: u8,
    }

    let mut groups: HashMap<(String, String, String), SwapGroup> = HashMap::new();
    let mut skipped_bad_rows = 0usize;

    for row in lines {
        let cells: Vec<&str> = row.split(sep).map(|s| s.trim().trim_matches('"')).collect();
        let Some(dt) = cells.get(idx_presents).and_then(|v| v.parse::<f64>().ok()) else {
            skipped_bad_rows += 1;
            continue;
        };
        if dt <= 0.0 || !dt.is_finite() {
            skipped_bad_rows += 1;
            continue;
        }
        let app = idx_app
            .and_then(|i| cells.get(i))
            .map_or("unknown", |s| *s)
            .to_owned();
        let pid_str = idx_pid.and_then(|i| cells.get(i)).copied().unwrap_or("").to_owned();
        let sc = idx_sc.and_then(|i| cells.get(i)).copied().unwrap_or("default").to_owned();
        let low = app.to_ascii_lowercase();
        if low.contains("launcher") || low.contains("webview") || low == "dwm.exe" || low == "explorer.exe" {
            continue;
        }
        let prio = if low.contains("game_scarlett") {
            1
        } else if low.contains("luffy") || low.contains("vodka") {
            2
        } else {
            3
        };

        let gpu_b = idx_gpu_busy.and_then(|i| cells.get(i)).and_then(|v| v.parse::<f64>().ok()).filter(|v| *v >= 0.0 && v.is_finite());
        let gpu_w = idx_gpu_wait.and_then(|i| cells.get(i)).and_then(|v| v.parse::<f64>().ok()).filter(|v| *v >= 0.0 && v.is_finite());
        let cpu_b = idx_cpu_busy.and_then(|i| cells.get(i)).and_then(|v| v.parse::<f64>().ok()).filter(|v| *v >= 0.0 && v.is_finite());
        let pres_s = idx_present_api.and_then(|i| cells.get(i)).and_then(|v| v.parse::<f64>().ok()).filter(|v| *v >= 0.0 && v.is_finite());
        let disp_int = idx_display.and_then(|i| cells.get(i)).and_then(|v| v.parse::<f64>().ok()).filter(|v| *v > 0.0 && v.is_finite())
            .or_else(|| idx_disp_time.and_then(|i| cells.get(i)).and_then(|v| v.parse::<f64>().ok()).filter(|v| *v > 0.0 && v.is_finite()));
        let dropped = idx_dropped
            .and_then(|i| cells.get(i))
            .is_some_and(|v| *v == "1" || v.eq_ignore_ascii_case("true") || v.eq_ignore_ascii_case("dropped"));
        let is_gen = idx_frame_type
            .and_then(|i| cells.get(i))
            .is_some_and(|v| {
                let lv = v.to_ascii_lowercase();
                lv.contains("xess") || lv.contains("dlss") || lv.contains("generated") || lv.contains("fg")
            });
        let time_ms = idx_time_sec
            .and_then(|i| cells.get(i))
            .and_then(|v| v.parse::<f64>().ok())
            .map(|sec| sec * 1000.0)
            .unwrap_or(0.0);

        let key = (app.clone(), pid_str.clone(), sc.clone());
        let g = groups.entry(key).or_insert_with(|| SwapGroup {
            app: app.clone(),
            pid: pid_str.parse::<u64>().ok(),
            swapchain: sc.clone(),
            prio,
            ..Default::default()
        });
        if dropped {
            g.dropped += 1;
        }
        if is_gen {
            g.generated += 1;
        }
        g.gpu_busy_sum += gpu_b.unwrap_or(1.0);
        g.rows.push(FrameSample {
            rel_ms: time_ms,
            abs_ms: None,
            category: None,
            dt_ms: dt,
            present_interval_ms: dt,
            display_interval_ms: if dropped { None } else { disp_int },
            cpu_busy_ms: cpu_b,
            cpu_prep_ms: None,
            gpu_busy_ms: gpu_b,
            gpu_wait_ms: gpu_w,
            pso_wait_ms: None,
            tex_copy_ms: None,
            frame_wait_ms: None,
            present_sync_ms: pres_s,
            is_generated: is_gen,
            fg_mult: if is_gen { 1 } else { 0 },
        });
    }

    anyhow::ensure!(
        !groups.is_empty(),
        "PresentMon CSV had no valid target game/Luffy swapchain rows ({skipped_bad_rows} non-data rows skipped)"
    );

    let swapchains_seen: Vec<String> = groups
        .values()
        .map(|g| format!("{} [PID {:?}] SwapChain={} ({}f)", g.app, g.pid, g.swapchain, g.rows.len()))
        .collect();

    // Pick primary gameplay swapchain: runtime target priority, highest GPU busy work & frame count
    let best = groups
        .into_values()
        .max_by(|a, b| {
            b.prio.cmp(&a.prio)
                .then_with(|| a.gpu_busy_sum.total_cmp(&b.gpu_busy_sum))
                .then_with(|| a.rows.len().cmp(&b.rows.len()))
        })
        .unwrap();

    let mut warnings = Vec::new();
    if skipped_bad_rows > 0 {
        warnings.push(format!("Skipped {skipped_bad_rows} malformed/zero-dt rows"));
    }
    if best.rows.len() < 30 {
        warnings.push(format!("Short capture ({} frames); capture >= 120s for reliable 1%/0.1% lows", best.rows.len()));
    }
    if swapchains_seen.len() > 1 {
        warnings.push(format!(
            "Selected primary gameplay swapchain {} among {} detected chains",
            best.swapchain,
            swapchains_seen.len()
        ));
    }

    let validation = PresentMonValidation {
        valid: true,
        schema_version,
        selected_process: Some(best.app),
        selected_pid: best.pid,
        selected_swapchain: Some(best.swapchain),
        swapchains_seen,
        dropped_frames: best.dropped,
        generated_frames_excluded: best.generated,
        warnings,
    };

    // Align PresentMon relative timestamps against markers (either cumulative rel_ms or first marker anchor)
    let mut rows = best.rows;
    let first_marker_ts = markers.first().map(|m| m.ts_ms);
    let mut accum_ms = 0.0f64;
    let base_rel = rows.first().map_or(0.0, |r| r.rel_ms);
    for (idx, r) in rows.iter_mut().enumerate() {
        let elapsed = if r.rel_ms > base_rel { r.rel_ms - base_rel } else { accum_ms };
        accum_ms += r.dt_ms;
        r.rel_ms = elapsed;
        if let Some(m0) = first_marker_ts {
            r.abs_ms = Some(m0 + elapsed);
        }
        // Merge matching-index JSONL wait/copy/pso details if sampled concurrently
        if let Some(j) = jsonl
            && let Some(js) = j.samples.get(idx)
        {
            r.cpu_prep_ms = js.cpu_prep_ms;
            r.pso_wait_ms = js.pso_wait_ms;
            r.tex_copy_ms = js.tex_copy_ms;
            r.frame_wait_ms = js.frame_wait_ms;
            if js.fg_mult > 0 {
                r.fg_mult = js.fg_mult;
            }
            if r.gpu_wait_ms.is_none() {
                r.gpu_wait_ms = js.gpu_wait_ms;
            }
            if r.category.is_none() {
                r.category = js.category.clone();
            }
        }
    }

    let (passes, gfx_ms, comp_ms, rt_ms, stalls) = match jsonl {
        Some(j) => (
            j.gpu_passes.clone(),
            j.gfx_gpu_ms,
            j.compute_gpu_ms,
            j.rt_gpu_ms,
            j.pso_stalls_ms.clone(),
        ),
        None => (Vec::new(), None, None, None, Vec::new()),
    };

    Ok(build_report_from_samples(
        format!("PresentMon CSV ({})", path.display()),
        rows,
        markers,
        passes,
        gfx_ms,
        comp_ms,
        rt_ms,
        &stalls,
        Some(validation),
        "Genuine per-frame PresentMon swapchain capture (menu/loading/startup excluded from world FPS).".into(),
    ))
}

fn build_report_from_samples(
    source_kind: String,
    mut samples: Vec<FrameSample>,
    markers: &[TimelineMarker],
    gpu_passes: Vec<GpuPassTiming>,
    _gfx_gpu_ms: Option<f64>,
    _compute_gpu_ms: Option<f64>,
    rt_gpu_ms: Option<f64>,
    pso_stalls_ms: &[f64],
    presentmon_validation: Option<PresentMonValidation>,
    notes: String,
) -> PerformanceReport {
    // Assign category to every sample from markers if not already set explicitly
    for s in &mut samples {
        if let Some(abs) = s.abs_ms
            && !markers.is_empty()
        {
            // Manual markers override runtime_auto where both exist near a timestamp
            let mut chosen: Option<&TimelineMarker> = None;
            for m in markers {
                if m.ts_ms <= abs {
                    if chosen.is_none_or(|c| m.ts_ms >= c.ts_ms || (m.source != "runtime_auto" && (abs - m.ts_ms) < 2000.0)) {
                        chosen = Some(m);
                    }
                }
            }
            if let Some(m) = chosen {
                if s.category.is_none() || m.source != "runtime_auto" {
                    s.category = Some(m.category.clone());
                }
            }
        }
        if s.category.is_none() {
            s.category = Some("world_gameplay".into());
        }
    }

    // Group into requested categories preserving fixed display ordering
    let ordered = [
        "startup",
        "pipeline_compilation",
        "loading_screens",
        "menus",
        "cutscenes",
        "walking",
        "driving",
        "combat",
        "dense_world",
        "world_gameplay",
    ];
    let mut by_cat: BTreeMap<String, Vec<&FrameSample>> = BTreeMap::new();
    for s in &samples {
        let cat = s.category.clone().unwrap_or_else(|| "world_gameplay".into());
        by_cat.entry(cat).or_default().push(s);
    }

    let mut categories = Vec::new();
    for &c in &ordered {
        if let Some(list) = by_cat.get(c) {
            categories.push(summarize_category(c, list));
        }
    }
    for (c, list) in &by_cat {
        if !ordered.contains(&c.as_str()) {
            categories.push(summarize_category(c, list));
        }
    }

    let world_refs: Vec<&FrameSample> = samples
        .iter()
        .filter(|s| {
            !is_excluded_from_world(s.category.as_deref().unwrap_or("world_gameplay"))
        })
        .collect();
    let world_only_summary = (!world_refs.is_empty()).then(|| summarize_category("world_only", &world_refs));

    // Headline gameplay metrics prefer world-only samples (excluding menus & loading screens!)
    let active_refs: Vec<&FrameSample> = if !world_refs.is_empty() {
        world_refs
    } else {
        samples.iter().collect()
    };
    let headline = summarize_category("headline", &active_refs);
    let rendered_only_dt: Vec<f64> = active_refs
        .iter()
        .filter(|s| !s.is_generated)
        .map(|s| s.dt_ms)
        .collect();
    let full_dist = if !rendered_only_dt.is_empty() {
        Some(compute_distribution(&rendered_only_dt))
    } else {
        None
    };

    let avg_col = |f: fn(&FrameSample) -> Option<f64>| -> Option<f64> {
        let vals: Vec<f64> = active_refs.iter().filter_map(|s| f(s)).collect();
        mean_opt(&vals)
    };
    let pso_mean = mean_opt(pso_stalls_ms).or_else(|| avg_col(|s| s.pso_wait_ms));
    let tex_mean = avg_col(|s| s.tex_copy_ms);
    let gpu_wait = avg_col(|s| s.gpu_wait_ms);
    let cpu_prep = avg_col(|s| s.cpu_prep_ms);
    let cpu_busy = avg_col(|s| s.cpu_busy_ms).or(cpu_prep);
    let gpu_busy = avg_col(|s| s.gpu_busy_ms);
    let pres_sync = avg_col(|s| s.present_sync_ms);
    let frame_wait = avg_col(|s| s.frame_wait_ms);

    let avg_ms = headline.avg_frame_ms.unwrap_or(0.0);
    let bottleneck = classify_bottleneck(avg_ms, cpu_busy, gpu_busy, pso_mean, tex_mean, gpu_wait);

    PerformanceReport {
        source_kind,
        status: TestStatus::Pass,
        is_per_frame: true,
        sample_count: samples.len(),
        rendered_fps: headline.rendered_fps,
        presented_fps: headline.presented_fps,
        displayed_fps: headline.displayed_fps,
        generated_fps: headline.generated_fps,
        avg_frame_ms: headline.avg_frame_ms,
        cpu_frame_ms: cpu_busy,
        cpu_prep_ms: cpu_prep,
        gpu_frame_ms: gpu_busy.or(gpu_wait),
        gpu_busy_ms: gpu_busy,
        gpu_wait_ms: gpu_wait,
        frame_wait_ms: frame_wait,
        low_1_pct_fps: full_dist.as_ref().map(|d| d.low_1_pct_fps),
        low_01_pct_fps: full_dist.as_ref().map(|d| d.low_01_pct_fps),
        p95_frame_ms: full_dist.as_ref().map(|d| d.p95_ms),
        p99_frame_ms: full_dist.as_ref().map(|d| d.p99_ms),
        over_33_33_ms_pct: full_dist.as_ref().map(|d| d.over_budget_pct),
        pipeline_wait_ms: pso_mean,
        gpu_queue_stall_ms: gpu_wait,
        tex_upload_stall_ms: tex_mean,
        rt_pass_ms: rt_gpu_ms,
        present_sync_ms: pres_sync,
        bottleneck,
        world_low_fps_diagnosis: String::new(), // populated cleanly by enrich_bottlenecks_with_context
        presentmon_validation,
        categories,
        world_only_summary,
        gpu_passes,
        ranked_bottlenecks: Vec::new(),
        synthetic_queue_frames: 0,
        synthetic_avg_submit_ms: 0.0,
        tools: Vec::new(),
        notes,
    }
}

fn summarize_category(category: &str, samples: &[&FrameSample]) -> CategoryPerfSummary {
    let rendered_dt: Vec<f64> = samples
        .iter()
        .filter(|s| !s.is_generated)
        .map(|s| s.dt_ms)
        .collect();
    let dist = (!rendered_dt.is_empty()).then(|| compute_distribution(&rendered_dt));

    let pres_dt: Vec<f64> = samples.iter().map(|s| s.present_interval_ms).collect();
    let pres_fps = mean_opt(&pres_dt).map(|m| 1000.0 / m.max(0.001));

    let disp_dt: Vec<f64> = samples.iter().filter_map(|s| s.display_interval_ms).collect();
    let disp_fps = mean_opt(&disp_dt).map(|m| 1000.0 / m.max(0.001));

    let gen_count = samples.iter().filter(|s| s.is_generated).count();
    let fg_avg_mult = if samples.is_empty() {
        0.0
    } else {
        samples.iter().map(|s| f64::from(s.fg_mult)).sum::<f64>() / samples.len() as f64
    };
    let generated_fps = if gen_count > 0 {
        let total_ms: f64 = samples.iter().map(|s| s.dt_ms).sum();
        Some(gen_count as f64 * 1000.0 / total_ms.max(0.001))
    } else {
        dist.as_ref().map(|d| d.avg_fps * fg_avg_mult)
    };

    let cpu_vals: Vec<f64> = samples.iter().filter_map(|s| s.cpu_busy_ms.or(s.cpu_prep_ms)).collect();
    let gpu_vals: Vec<f64> = samples.iter().filter_map(|s| s.gpu_busy_ms).collect();

    CategoryPerfSummary {
        category: category.to_owned(),
        exclude_from_world: is_excluded_from_world(category),
        sample_count: samples.len(),
        is_per_frame: true,
        rendered_fps: dist.as_ref().map(|d| d.avg_fps),
        presented_fps: pres_fps,
        displayed_fps: disp_fps,
        generated_fps,
        avg_frame_ms: dist.as_ref().map(|d| d.avg_ms),
        cpu_frame_ms: mean_opt(&cpu_vals),
        gpu_frame_ms: mean_opt(&gpu_vals),
        low_1_pct_fps: dist.as_ref().map(|d| d.low_1_pct_fps),
        p95_frame_ms: dist.as_ref().map(|d| d.p95_ms),
        p99_frame_ms: dist.as_ref().map(|d| d.p99_ms),
        over_33_33_ms_pct: dist.as_ref().map(|d| d.over_budget_pct),
    }
}

fn parse_validator_jsonl_raw(path: &Path) -> anyhow::Result<JsonlParsed> {
    let text = std::fs::read_to_string(path)?;
    let mut parsed = JsonlParsed::default();

    for line in text.lines() {
        let Ok(v) = Json::parse(line) else {
            continue;
        };
        let ts = v.get("ts_ms").and_then(Json::as_f64).unwrap_or(0.0);
        match v.get("kind").and_then(Json::as_str) {
            Some("frame_sample") => {
                if let Some(dt) = v.get("dt_ms").and_then(Json::as_f64)
                    && dt > 0.0
                {
                    let fg_each = v.get("fg_each").and_then(Json::as_u64).unwrap_or(0) as u32;
                    parsed.samples.push(FrameSample {
                        rel_ms: 0.0,
                        abs_ms: Some(ts),
                        category: v.get("state").and_then(Json::as_str).map(normalize_category),
                        dt_ms: dt,
                        present_interval_ms: dt,
                        display_interval_ms: None,
                        cpu_busy_ms: v.get("prep_ms").and_then(Json::as_f64),
                        cpu_prep_ms: v.get("prep_ms").and_then(Json::as_f64),
                        gpu_busy_ms: None,
                        gpu_wait_ms: v.get("gpu_wait_ms").and_then(Json::as_f64),
                        pso_wait_ms: v.get("pso_wait_ms").and_then(Json::as_f64),
                        tex_copy_ms: v.get("copies_ms").and_then(Json::as_f64),
                        frame_wait_ms: v.get("frame_wait_ms").and_then(Json::as_f64),
                        present_sync_ms: v.get("present_ms").and_then(Json::as_f64),
                        is_generated: false,
                        fg_mult: fg_each,
                    });
                }
            }
            Some("state_marker") => {
                if let Some(st) = v.get("state").and_then(Json::as_str) {
                    parsed.markers.push(TimelineMarker {
                        ts_ms: ts,
                        category: normalize_category(st),
                        source: v
                            .get("source")
                            .and_then(Json::as_str)
                            .unwrap_or("runtime_auto")
                            .to_owned(),
                    });
                }
            }
            Some("gpu_pass_summary") => {
                parsed.gfx_gpu_ms = v.get("gfx_ms").and_then(Json::as_f64);
                parsed.compute_gpu_ms = v.get("compute_ms").and_then(Json::as_f64);
                parsed.rt_gpu_ms = v.get("rt_ms").and_then(Json::as_f64);
                if let Some(arr) = v.get("passes").and_then(Json::as_arr) {
                    let mut list = Vec::new();
                    for p in arr {
                        if let Some(name) = p.get("name").and_then(Json::as_str) {
                            list.push(GpuPassTiming {
                                name: name.to_owned(),
                                queue: p.get("queue").and_then(Json::as_str).unwrap_or("Graphics").to_owned(),
                                avg_ms: p.get("avg_ms").and_then(Json::as_f64).unwrap_or(0.0),
                                stretches_per_frame: p.get("stretches").and_then(Json::as_f64).unwrap_or(0.0),
                                longest_ms: p.get("longest_ms").and_then(Json::as_f64).unwrap_or(0.0),
                                is_rt: p.get("is_rt").and_then(Json::as_bool).unwrap_or(false),
                            });
                        }
                    }
                    if !list.is_empty() {
                        parsed.gpu_passes = list;
                    }
                }
            }
            Some("frame_window") => {
                if let Some(f) = v.get("fps").and_then(Json::as_f64) {
                    parsed.window_fps.push(f);
                }
                if let Some(m) = v.get("frame_ms").and_then(Json::as_f64) {
                    parsed.window_frame_ms.push(m);
                }
                if let Some(c) = v.get("cpu_submit_ms").and_then(Json::as_f64) {
                    parsed.window_cpu_ms.push(c);
                }
                if let Some(g) = v.get("gpu_wait_ms").and_then(Json::as_f64) {
                    parsed.window_gpu_wait_ms.push(g);
                }
                if let Some(cp) = v.get("copy_ms").and_then(Json::as_f64) {
                    parsed.window_copy_ms.push(cp);
                }
            }
            Some("pipeline_stall") => {
                if let Some(w) = v.get("waited_ms").and_then(Json::as_f64) {
                    parsed.pso_stalls_ms.push(w);
                }
            }
            _ => {}
        }
    }
    Ok(parsed)
}

#[allow(clippy::too_many_arguments)]
fn build_averaged_window_report(
    source_kind: String,
    window_frame_ms: &[f64],
    window_cpu_ms: &[f64],
    window_gpu_wait_ms: &[f64],
    window_copy_ms: &[f64],
    pso_stalls_ms: &[f64],
    gpu_passes: Vec<GpuPassTiming>,
    rt_gpu_ms: Option<f64>,
) -> PerformanceReport {
    let avg_ms = mean_opt(window_frame_ms);
    let avg_fps = avg_ms.map(|m| 1000.0 / m.max(0.001));
    let cpu_avg = mean_opt(window_cpu_ms);
    let gpu_wait = mean_opt(window_gpu_wait_ms);
    let tex_avg = mean_opt(window_copy_ms);
    let pso_avg = mean_opt(pso_stalls_ms);
    let bottleneck = classify_bottleneck(avg_ms.unwrap_or(0.0), cpu_avg, None, pso_avg, tex_avg, gpu_wait);

    PerformanceReport {
        source_kind,
        status: TestStatus::Unverified,
        is_per_frame: false,
        sample_count: window_frame_ms.len(),
        rendered_fps: avg_fps,
        presented_fps: None,
        displayed_fps: None,
        generated_fps: None,
        avg_frame_ms: avg_ms,
        cpu_frame_ms: cpu_avg,
        cpu_prep_ms: cpu_avg,
        gpu_frame_ms: gpu_wait,
        gpu_busy_ms: None,
        gpu_wait_ms: gpu_wait,
        frame_wait_ms: None,
        // NEVER compute P95 / P99 / 1% low from 1-second averaged windows!
        low_1_pct_fps: None,
        low_01_pct_fps: None,
        p95_frame_ms: None,
        p99_frame_ms: None,
        over_33_33_ms_pct: None,
        pipeline_wait_ms: pso_avg,
        gpu_queue_stall_ms: gpu_wait,
        tex_upload_stall_ms: tex_avg,
        rt_pass_ms: rt_gpu_ms,
        present_sync_ms: None,
        bottleneck,
        world_low_fps_diagnosis: "Averaged 1-second windows only; per-frame percentiles (P95/P99/1% low) withheld — run PresentMon or per-frame JSONL capture.".into(),
        presentmon_validation: None,
        categories: Vec::new(),
        world_only_summary: None,
        gpu_passes,
        ranked_bottlenecks: Vec::new(),
        synthetic_queue_frames: 0,
        synthetic_avg_submit_ms: 0.0,
        tools: Vec::new(),
        notes: format!(
            "Coarse {} 1-second averaged windows only; P95/P99/1% lows intentionally omitted (requires per-frame telemetry).",
            window_frame_ms.len()
        ),
    }
}

fn parse_runtime_log_coarse(path: &Path) -> anyhow::Result<PerformanceReport> {
    let text = std::fs::read_to_string(path)?;
    let mut frame_ms = Vec::new();
    let mut prep_ms = Vec::new();
    let mut copies_ms = Vec::new();
    let mut gpu_ms = Vec::new();
    let mut hitch_gpu_wait = Vec::new();
    let mut hitch_prep = Vec::new();
    let mut hitch_pso = Vec::new();
    let mut hitch_reflex = Vec::new();
    let mut hitch_frame_wait = Vec::new();
    let mut hitch_copies = Vec::new();

    for line in text.lines() {
        // Summary line: `21.6 fps, 46.2 ms/frame (8.3 ms preparing: copies 0.1 ms ...; 1.6 ms on the GPU; ...)`
        if let Some(pos) = line.find("ms/frame") {
            let before = line[..pos].trim_end();
            if let Some(num) = before.split_whitespace().last().and_then(|s| s.parse::<f64>().ok())
                && num > 0.0
            {
                frame_ms.push(num);
            }
            if let Some(p) = line.find(" ms preparing:")
                && let Some(val) = line[..p].split('(').next_back().and_then(|s| s.trim().parse::<f64>().ok())
            {
                prep_ms.push(val);
            }
            if let Some(p) = line.find(" ms on the GPU;")
                && let Some(val) = line[..p].split(';').next_back().and_then(|s| s.trim().parse::<f64>().ok())
            {
                gpu_ms.push(val);
            }
            if let Some(p) = line.find("copies ") {
                if let Some(val) = line[p + 7..].split_whitespace().next().and_then(|s| s.parse::<f64>().ok()) {
                    copies_ms.push(val);
                }
            }
        }
        // Individual slow-frame breakdown lines: `hitch: frame interval exceeded threshold dt_ms=...`
        if line.contains("hitch: frame interval exceeded threshold") {
            let kv = |k: &str| extract_kv_f64(line, k);
            if let Some(v) = kv("gpu_wait_ms=") { hitch_gpu_wait.push(v); }
            if let Some(v) = kv("prep_ms=") { hitch_prep.push(v); }
            if let Some(v) = kv("pso_wait_ms=") && v > 0.0 { hitch_pso.push(v); }
            if let Some(v) = kv("reflex_ms=") { hitch_reflex.push(v); }
            if let Some(v) = kv("frame_wait_ms=") { hitch_frame_wait.push(v); }
            if let Some(v) = kv("copies_ms=") { hitch_copies.push(v); }
        }
    }
    anyhow::ensure!(!frame_ms.is_empty(), "No frame timing samples in log");

    let mut rep = build_averaged_window_report(
        format!("Luffy Runtime Log Coarse Windows ({})", path.display()),
        &frame_ms,
        &if hitch_prep.is_empty() { prep_ms } else { hitch_prep },
        &hitch_gpu_wait,
        &if hitch_copies.is_empty() { copies_ms } else { hitch_copies },
        &hitch_pso,
        Vec::new(),
        None,
    );
    rep.gpu_frame_ms = mean_opt(&gpu_ms);
    rep.present_sync_ms = mean_opt(&hitch_reflex);
    rep.frame_wait_ms = mean_opt(&hitch_frame_wait);
    if !hitch_gpu_wait.is_empty() || !hitch_reflex.is_empty() {
        rep.notes = format!(
            "Coarse {} ms/frame windows + {} hitch spike breakdowns (true full-session P95/P99/1% low withheld without PresentMon CSV / frame_sample JSONL).",
            frame_ms.len(),
            hitch_gpu_wait.len().max(hitch_reflex.len())
        );
    }
    Ok(rep)
}

fn extract_kv_f64(line: &str, key: &str) -> Option<f64> {
    let idx = line.find(key)?;
    let rest = &line[idx + key.len()..];
    rest.split_whitespace().next()?.parse::<f64>().ok()
}

struct DistStats {
    avg_ms: f64,
    avg_fps: f64,
    p95_ms: f64,
    p99_ms: f64,
    low_1_pct_fps: f64,
    low_01_pct_fps: f64,
    over_budget_pct: f64,
}

fn compute_distribution(samples: &[f64]) -> DistStats {
    let sum: f64 = samples.iter().sum();
    let avg_ms = sum / samples.len() as f64;
    let avg_fps = 1000.0 / avg_ms.max(0.001);

    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));

    let pct_val = |p: f64| -> f64 {
        let idx = ((sorted.len() as f64 * p).floor() as usize).min(sorted.len() - 1);
        sorted[idx]
    };
    let tail_fps = |worst_frac: f64| -> f64 {
        let take = ((sorted.len() as f64 * worst_frac).ceil() as usize).max(1);
        let tail = &sorted[sorted.len() - take..];
        let avg = tail.iter().sum::<f64>() / tail.len() as f64;
        1000.0 / avg.max(0.001)
    };
    let missed = samples.iter().filter(|&&dt| dt > 33.333).count();

    DistStats {
        avg_ms,
        avg_fps,
        p95_ms: pct_val(0.95),
        p99_ms: pct_val(0.99),
        low_1_pct_fps: tail_fps(0.01),
        low_01_pct_fps: tail_fps(0.001),
        over_budget_pct: missed as f64 * 100.0 / samples.len() as f64,
    }
}

fn classify_bottleneck(
    avg_ms: f64,
    cpu_ms: Option<f64>,
    gpu_ms: Option<f64>,
    pso_wait_ms: Option<f64>,
    tex_ms: Option<f64>,
    sync_ms: Option<f64>,
) -> String {
    if avg_ms <= 0.001 {
        return "Unverified".into();
    }
    if avg_ms <= 33.333 {
        return "Balanced (Within 33.33 ms / 30 FPS Target)".into();
    }
    if pso_wait_ms.unwrap_or(0.0) > 10.0 {
        return "Sync / Pipeline-Compilation-Bound".into();
    }
    if tex_ms.unwrap_or(0.0) > 8.0 {
        return "Memory / Texture-Upload-Bound".into();
    }
    match (cpu_ms, gpu_ms, sync_ms) {
        (Some(c), Some(g), _) if c > g * 1.15 => "CPU-Bound".into(),
        (Some(c), Some(g), _) if g > c * 1.15 => "GPU-Bound".into(),
        (_, _, Some(s)) if s > avg_ms * 0.45 => "Synchronization-Bound".into(),
        _ => "Over 33.33 ms Budget (Check Ranked Bottlenecks)".into(),
    }
}

fn mean_opt(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_presentmon_v2_selects_primary_swapchain_and_splits_generated_frames() {
        let p = std::env::temp_dir().join(format!("luffy_pmon_v2_{}.csv", std::process::id()));
        let mut csv = String::from(
            "Application,ProcessID,SwapChainAddress,TimeInSeconds,FrameType,FrameTime,DisplayedTime,GPUBusy,CPUBusy,Dropped\n",
        );
        // Overlay / launcher chain that should be ignored
        csv.push_str("Luffy.Launcher.exe,100,0x1111,0.01,Application,16.6,16.6,0.2,0.5,0\n");
        // Tiny secondary swapchain on Luffy.exe
        csv.push_str("Luffy.exe,200,0x2222,0.02,Application,33.3,33.3,0.1,0.1,0\n");
        // Primary gameplay swapchain with mix of rendered & FG frames
        for i in 0..80 {
            let t = 0.1 + (i as f64) * 0.04;
            let ftype = if i % 2 == 0 { "Application" } else { "Intel XeSS-FG" };
            let ft = if i % 2 == 0 { 80.0 } else { 40.0 }; // 80ms render (12.5 FPS rendered, ~20 FPS with FG)
            csv.push_str(&format!("Luffy.exe,200,0x9999,{t:.3},{ftype},{ft},{ft},68.0,15.0,0\n"));
        }
        std::fs::write(&p, csv).unwrap();
        let rep = parse_presentmon_csv(&p, &[], None).unwrap();
        let _ = std::fs::remove_file(&p);
        assert!(rep.is_per_frame);
        let pmv = rep.presentmon_validation.unwrap();
        assert_eq!(pmv.schema_version, "PresentMon v2");
        assert_eq!(pmv.selected_swapchain.as_deref(), Some("0x9999"));
        assert_eq!(pmv.generated_frames_excluded, 40);
        // Rendered FPS excludes generated frames (~12.5 FPS, NOT ~16.7 FPS!)
        assert!((rep.rendered_fps.unwrap() - 12.5).abs() < 0.2);
        assert!(rep.generated_fps.unwrap() > 8.0);
    }

    #[test]
    fn refuses_percentiles_from_averaged_one_second_windows() {
        let p = std::env::temp_dir().join(format!("luffy_1s_win_{}.jsonl", std::process::id()));
        std::fs::write(
            &p,
            "{\"ts_ms\":1000,\"kind\":\"frame_window\",\"fps\":12.0,\"frame_ms\":83.3,\"cpu_submit_ms\":8.0,\"gpu_wait_ms\":40.0,\"copy_ms\":2.0}\n\
             {\"ts_ms\":2000,\"kind\":\"frame_window\",\"fps\":12.5,\"frame_ms\":80.0,\"cpu_submit_ms\":7.5,\"gpu_wait_ms\":38.0,\"copy_ms\":2.0}\n",
        )
        .unwrap();
        let j = parse_validator_jsonl_raw(&p).unwrap();
        let _ = std::fs::remove_file(&p);
        let rep = build_averaged_window_report(
            "test".into(),
            &j.window_frame_ms,
            &j.window_cpu_ms,
            &j.window_gpu_wait_ms,
            &j.window_copy_ms,
            &j.pso_stalls_ms,
            Vec::new(),
            None,
        );
        assert!(!rep.is_per_frame);
        assert!(rep.p95_frame_ms.is_none());
        assert!(rep.p99_frame_ms.is_none());
        assert!(rep.low_1_pct_fps.is_none());
    }

    #[test]
    fn excludes_menus_and_loading_from_world_fps_and_ranks_bottlenecks() {
        let samples = vec![
            FrameSample { rel_ms: 0.0, abs_ms: Some(1000.0), category: Some("menus".into()), dt_ms: 8.3, present_interval_ms: 8.3, display_interval_ms: None, cpu_busy_ms: Some(2.0), cpu_prep_ms: None, gpu_busy_ms: Some(4.0), gpu_wait_ms: None, pso_wait_ms: None, tex_copy_ms: None, frame_wait_ms: None, present_sync_ms: None, is_generated: false, fg_mult: 0 },
            FrameSample { rel_ms: 100.0, abs_ms: Some(2000.0), category: Some("loading_screens".into()), dt_ms: 10.0, present_interval_ms: 10.0, display_interval_ms: None, cpu_busy_ms: Some(2.0), cpu_prep_ms: None, gpu_busy_ms: Some(5.0), gpu_wait_ms: None, pso_wait_ms: None, tex_copy_ms: None, frame_wait_ms: None, present_sync_ms: None, is_generated: false, fg_mult: 0 },
            FrameSample { rel_ms: 200.0, abs_ms: Some(3000.0), category: Some("walking".into()), dt_ms: 90.0, present_interval_ms: 90.0, display_interval_ms: None, cpu_busy_ms: Some(14.0), cpu_prep_ms: None, gpu_busy_ms: Some(82.0), gpu_wait_ms: None, pso_wait_ms: Some(12.0), tex_copy_ms: None, frame_wait_ms: None, present_sync_ms: None, is_generated: false, fg_mult: 0 },
        ];
        let mut rep = build_report_from_samples(
            "test".into(),
            samples,
            &[],
            Vec::new(),
            None,
            None,
            Some(46.0),
            &[12.0],
            None,
            "".into(),
        );
        // Must reflect walking (~11.1 FPS), NOT menu-inflated ~27 FPS!
        assert!((rep.rendered_fps.unwrap() - 1000.0 / 90.0).abs() < 0.2);
        let mem = MemoryReport {
            physical_vram_mb: 7899.0, dxgi_budget_mb: 7131.0, dedicated_used_mb: 6900.0, shared_used_mb: 400.0,
            sys_total_ram_mb: 24280.0, sys_avail_ram_mb: 8000.0, process_working_set_mb: 5000.0, process_private_commit_mb: 6000.0,
            cardmem_target_mb: 6500.0, cardmem_compaction_mb: 6800.0, stress_peak_used_mb: 0.0, stress_shared_spill_mb: 0.0, stress_frag_delta_mb: 0.0,
            stress_status: TestStatus::Pass, live_pressure_events: 2, live_max_pressure_level: 2, quality_reduction_detected: false,
            quality_reduction_detail: "".into(), leak_suspected: false, detail: "".into(),
        };
        let pipes = PipelineReport {
            cache_dir: None, cache_present: false, total_discovered: 0, unique_keys: 0, duplicate_requests: 0,
            graphics_pipelines: 0, mesh_pipelines: 0, compute_pipelines: 0, other_pipelines: 0, required_drawn_or_compute: 0,
            speculative_unused: 0, canonical_dedup_candidates: 0, quad_variants: 0, warm_manifest_entries: 0, cached_blobs_count: 0,
            cached_blobs_mb: 0.0, shader_cache_files: 0, shader_cache_mb: 0.0, log_shader_translate_ms: None, log_pso_compile_ms: None,
            log_cache_hits: None, log_cache_misses: None, log_failed_pipelines: 0, log_missing_pipelines: 0,
            log_first_use_stalls: 3, log_worst_stall_ms: Some(12.0), root_cause_88497: "".into(), dedup_recommendations: vec![],
            isolated_bench_dir: None, dxc_compile_ms: None, bench_blob_kb: None, worker_bench: vec![],
        };
        enrich_bottlenecks_with_context(&mut rep, &mem, &pipes);
        assert_eq!(rep.ranked_bottlenecks[0].category, "Ray Tracing / BVH Walkers");
        assert!(rep.world_low_fps_diagnosis.contains("11.1 FPS"));
    }
}
