use std::path::{Path, PathBuf};
use std::time::Instant;

use luffy_gpu_check::d3d::GpuCtx;

use crate::json::Json;
use crate::model::{PerformanceReport, TestStatus, ToolAvailability};

pub fn run_all(
    ctx: &GpuCtx,
    presentmon_csv: Option<&Path>,
    runtime_log: Option<&Path>,
    validator_jsonl: Option<&Path>,
    synthetic_frames: usize,
) -> PerformanceReport {
    let tools = detect_tools();
    let (synth_frames, synth_avg_ms) = measure_synthetic_queue_pacing(ctx, synthetic_frames.max(10));

    if let Some(csv) = presentmon_csv
        && let Ok(mut rep) = parse_presentmon_csv(csv)
    {
        rep.synthetic_queue_frames = synth_frames;
        rep.synthetic_avg_submit_ms = synth_avg_ms;
        rep.tools = tools;
        return rep;
    }

    if let Some(jsonl) = validator_jsonl
        && let Ok(mut rep) = parse_validator_jsonl(jsonl)
    {
        rep.synthetic_queue_frames = synth_frames;
        rep.synthetic_avg_submit_ms = synth_avg_ms;
        rep.tools = tools;
        return rep;
    }

    if let Some(log) = runtime_log
        && let Ok(mut rep) = parse_runtime_log(log)
    {
        rep.synthetic_queue_frames = synth_frames;
        rep.synthetic_avg_submit_ms = synth_avg_ms;
        rep.tools = tools;
        return rep;
    }

    PerformanceReport {
        source_kind: "None (Standalone GPU Queue Pacing Only)".into(),
        status: TestStatus::Unverified,
        sample_count: 0,
        rendered_fps: None,
        displayed_fps: None,
        generated_fps: None,
        avg_frame_ms: None,
        cpu_frame_ms: None,
        gpu_frame_ms: None,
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
        bottleneck: "Unverified (no live gameplay PresentMon CSV or runtime frame log provided)".into(),
        synthetic_queue_frames: synth_frames,
        synthetic_avg_submit_ms: synth_avg_ms,
        tools,
        notes: format!(
            "Synthetic D3D12 command queue + fence roundtrip over {synth_frames} empty frames measured {synth_avg_ms:.3} ms/submit; \
             this does NOT represent live game FPS."
        ),
    }
}

pub fn detect_tools() -> Vec<ToolAvailability> {
    let pmon = find_any(&[
        "PresentMon.exe",
        "PresentMon-x64.exe",
        "PresentMon-2.0.0-x64.exe",
    ], &[
        r"C:\Program Files\PresentMon",
        r"C:\Program Files\Intel\PresentMon",
    ]);
    let pix = find_any(&["WinPixGpuCapturer.dll", "PIX.exe"], &[
        r"C:\Program Files\Microsoft PIX",
    ]);
    let nsight = find_any(&["nsys.exe", "ncu.exe", "ngfx-ui.exe"], &[
        r"C:\Program Files\NVIDIA Corporation\Nsight Systems",
        r"C:\Program Files\NVIDIA Corporation\Nsight Graphics",
    ]);
    vec![
        ToolAvailability {
            name: "PresentMon".into(),
            available: pmon.is_some(),
            path: pmon,
            command_hint: "PresentMon.exe --process_name Luffy.exe --output_file presentmon.csv --terminate_on_proc_exit".into(),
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

fn which(exe: &str) -> Option<PathBuf> {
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

pub fn parse_presentmon_csv(path: &Path) -> anyhow::Result<PerformanceReport> {
    let text = std::fs::read_to_string(path)?;
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header = lines.next().ok_or_else(|| anyhow::anyhow!("Empty CSV"))?;
    let cols: Vec<&str> = header.split(',').map(str::trim).collect();
    let find_col = |cands: &[&str]| {
        cols.iter()
            .position(|h| cands.iter().any(|c| h.eq_ignore_ascii_case(c)))
    };

    let idx_presents = find_col(&["MsBetweenPresents", "FrameTime"])
        .ok_or_else(|| anyhow::anyhow!("Missing MsBetweenPresents column"))?;
    let idx_display = find_col(&["MsBetweenDisplayChange"]);
    let idx_gpu = find_col(&["MsGPUActive", "GpuTime", "MsBetweenAppStartAndGpuComplete"]);
    let idx_cpu = find_col(&["MsCPUBusy", "CpuTime"]);
    let idx_present = find_col(&["MsUntilDisplayed", "MsInPresentAPI"]);
    let idx_dropped = find_col(&["Dropped"]);

    let mut frame_times = Vec::new();
    let mut disp_times = Vec::new();
    let mut gpu_times = Vec::new();
    let mut cpu_times = Vec::new();
    let mut present_times = Vec::new();
    let mut dropped_frames = 0usize;

    for row in lines {
        let cells: Vec<&str> = row.split(',').map(str::trim).collect();
        let Some(dt) = cells.get(idx_presents).and_then(|v| v.parse::<f64>().ok()) else {
            continue;
        };
        if dt <= 0.0 || !dt.is_finite() {
            continue;
        }
        frame_times.push(dt);
        if let Some(i) = idx_display
            && let Some(d) = cells.get(i).and_then(|v| v.parse::<f64>().ok())
            && d > 0.0
        {
            disp_times.push(d);
        }
        if let Some(i) = idx_gpu
            && let Some(g) = cells.get(i).and_then(|v| v.parse::<f64>().ok())
        {
            gpu_times.push(g);
        }
        if let Some(i) = idx_cpu
            && let Some(c) = cells.get(i).and_then(|v| v.parse::<f64>().ok())
        {
            cpu_times.push(c);
        }
        if let Some(i) = idx_present
            && let Some(p) = cells.get(i).and_then(|v| v.parse::<f64>().ok())
        {
            present_times.push(p);
        }
        if let Some(i) = idx_dropped
            && cells.get(i).is_some_and(|v| *v == "1" || v.eq_ignore_ascii_case("true"))
        {
            dropped_frames += 1;
        }
    }
    anyhow::ensure!(!frame_times.is_empty(), "No valid frame samples in {}", path.display());

    let stats = compute_distribution(&frame_times);
    let avg_disp_fps = if disp_times.is_empty() {
        None
    } else {
        Some(1000.0 / (disp_times.iter().sum::<f64>() / disp_times.len() as f64))
    };
    let cpu_avg = mean_opt(&cpu_times);
    let gpu_avg = mean_opt(&gpu_times);
    let pres_avg = mean_opt(&present_times);
    let bottleneck = classify_bottleneck(stats.avg_ms, cpu_avg, gpu_avg, None, None, pres_avg);

    Ok(PerformanceReport {
        source_kind: format!("PresentMon CSV ({})", path.display()),
        status: TestStatus::Pass,
        sample_count: frame_times.len(),
        rendered_fps: Some(stats.avg_fps),
        displayed_fps: avg_disp_fps,
        generated_fps: Some(0.0), // PresentMon rendered metric excludes FG; update if FG telemetry present
        avg_frame_ms: Some(stats.avg_ms),
        cpu_frame_ms: cpu_avg,
        gpu_frame_ms: gpu_avg,
        low_1_pct_fps: Some(stats.low_1_pct_fps),
        low_01_pct_fps: Some(stats.low_01_pct_fps),
        p95_frame_ms: Some(stats.p95_ms),
        p99_frame_ms: Some(stats.p99_ms),
        over_33_33_ms_pct: Some(stats.over_budget_pct),
        pipeline_wait_ms: None,
        gpu_queue_stall_ms: None,
        tex_upload_stall_ms: None,
        rt_pass_ms: None,
        present_sync_ms: pres_avg,
        bottleneck,
        synthetic_queue_frames: 0,
        synthetic_avg_submit_ms: 0.0,
        tools: Vec::new(),
        notes: format!("Dropped frames reported by PresentMon: {dropped_frames}"),
    })
}

fn parse_validator_jsonl(path: &Path) -> anyhow::Result<PerformanceReport> {
    let text = std::fs::read_to_string(path)?;
    let mut frame_ms = Vec::new();
    let mut cpu_ms = Vec::new();
    let mut gpu_wait_ms = Vec::new();
    let mut copy_ms = Vec::new();
    let mut pso_stalls = Vec::new();

    for line in text.lines() {
        let Ok(v) = Json::parse(line) else { continue };
        match v.get("kind").and_then(Json::as_str) {
            Some("frame_window") => {
                if let Some(m) = v.get("frame_ms").and_then(Json::as_f64) {
                    frame_ms.push(m);
                }
                if let Some(c) = v.get("cpu_submit_ms").and_then(Json::as_f64) {
                    cpu_ms.push(c);
                }
                if let Some(g) = v.get("gpu_wait_ms").and_then(Json::as_f64) {
                    gpu_wait_ms.push(g);
                }
                if let Some(cp) = v.get("copy_ms").and_then(Json::as_f64) {
                    copy_ms.push(cp);
                }
            }
            Some("pipeline_stall") => {
                if let Some(w) = v.get("waited_ms").and_then(Json::as_f64) {
                    pso_stalls.push(w);
                }
            }
            _ => {}
        }
    }
    anyhow::ensure!(!frame_ms.is_empty(), "No frame_window samples in JSONL");

    let dist = compute_distribution(&frame_ms);
    let cpu_avg = mean_opt(&cpu_ms);
    let gpu_wait = mean_opt(&gpu_wait_ms);
    let tex_avg = mean_opt(&copy_ms);
    let pso_avg = mean_opt(&pso_stalls);
    let bottleneck = classify_bottleneck(dist.avg_ms, cpu_avg, None, pso_avg, tex_avg, gpu_wait);

    Ok(PerformanceReport {
        source_kind: format!("Luffy Validator JSONL ({})", path.display()),
        status: TestStatus::Pass,
        sample_count: frame_ms.len(),
        rendered_fps: Some(dist.avg_fps),
        displayed_fps: Some(dist.avg_fps),
        generated_fps: None,
        avg_frame_ms: Some(dist.avg_ms),
        cpu_frame_ms: cpu_avg,
        gpu_frame_ms: gpu_wait,
        low_1_pct_fps: Some(dist.low_1_pct_fps),
        low_01_pct_fps: Some(dist.low_01_pct_fps),
        p95_frame_ms: Some(dist.p95_ms),
        p99_frame_ms: Some(dist.p99_ms),
        over_33_33_ms_pct: Some(dist.over_budget_pct),
        pipeline_wait_ms: pso_avg,
        gpu_queue_stall_ms: gpu_wait,
        tex_upload_stall_ms: tex_avg,
        rt_pass_ms: None,
        present_sync_ms: None,
        bottleneck,
        synthetic_queue_frames: 0,
        synthetic_avg_submit_ms: 0.0,
        tools: Vec::new(),
        notes: format!("Parsed {} 1s frame windows and {} PSO stall events", frame_ms.len(), pso_stalls.len()),
    })
}

fn parse_runtime_log(path: &Path) -> anyhow::Result<PerformanceReport> {
    let text = std::fs::read_to_string(path)?;
    let mut frame_ms = Vec::new();
    for line in text.lines() {
        // Matches `X.X fps, Y.YY ms/frame`
        if let Some(pos) = line.find("ms/frame") {
            let before = line[..pos].trim_end();
            if let Some(num) = before.split_whitespace().last().and_then(|s| s.parse::<f64>().ok())
                && num > 0.0
            {
                frame_ms.push(num);
            }
        }
    }
    anyhow::ensure!(!frame_ms.is_empty(), "No frame timing samples in log");
    let dist = compute_distribution(&frame_ms);
    let bottleneck = classify_bottleneck(dist.avg_ms, None, None, None, None, None);
    Ok(PerformanceReport {
        source_kind: format!("Luffy Runtime Log ({})", path.display()),
        status: TestStatus::Pass,
        sample_count: frame_ms.len(),
        rendered_fps: Some(dist.avg_fps),
        displayed_fps: None,
        generated_fps: None,
        avg_frame_ms: Some(dist.avg_ms),
        cpu_frame_ms: None,
        gpu_frame_ms: None,
        low_1_pct_fps: Some(dist.low_1_pct_fps),
        low_01_pct_fps: Some(dist.low_01_pct_fps),
        p95_frame_ms: Some(dist.p95_ms),
        p99_frame_ms: Some(dist.p99_ms),
        over_33_33_ms_pct: Some(dist.over_budget_pct),
        pipeline_wait_ms: None,
        gpu_queue_stall_ms: None,
        tex_upload_stall_ms: None,
        rt_pass_ms: None,
        present_sync_ms: None,
        bottleneck,
        synthetic_queue_frames: 0,
        synthetic_avg_submit_ms: 0.0,
        tools: Vec::new(),
        notes: format!("Parsed {} ms/frame samples from runtime log", frame_ms.len()),
    })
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
        _ => "Over 33.33 ms Budget (Run Nsight/PIX for fine GPU/CPU attribution)".into(),
    }
}

fn mean_opt(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_presentmon_csv_and_computes_percentiles() {
        let p = std::env::temp_dir().join(format!("luffy_pmon_{}.csv", std::process::id()));
        let mut csv = String::from("Application,MsBetweenPresents,MsBetweenDisplayChange,MsGPUActive,MsCPUBusy,Dropped\n");
        for i in 0..100 {
            let dt = if i >= 95 { 45.0 } else { 32.0 };
            csv.push_str(&format!("Luffy.exe,{dt},{dt},25.0,12.0,0\n"));
        }
        std::fs::write(&p, csv).unwrap();
        let rep = parse_presentmon_csv(&p).unwrap();
        let _ = std::fs::remove_file(&p);
        assert_eq!(rep.sample_count, 100);
        assert!((rep.p95_frame_ms.unwrap() - 45.0).abs() < 0.01);
        assert!((rep.over_33_33_ms_pct.unwrap() - 5.0).abs() < 0.01);
        assert!(rep.rendered_fps.unwrap() > 29.0);
    }
}
