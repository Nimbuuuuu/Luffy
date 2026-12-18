use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use luffy_gpu_check::d3d::GpuCtx;
use windows::Win32::Graphics::Direct3D12::D3D12_RAYTRACING_TIER_1_1;

use crate::model::{BuildDiffReport, ExecutableStamp, HostProvenance, TestStatus, ValidatorReport};

pub fn collect_provenance(ctx: &GpuCtx, debug_layer: bool, extra_settings: BTreeMap<String, String>) -> HostProvenance {
    let mem = ctx.memory_snapshot().ok();
    let (git_commit, git_dirty) = git_state();
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from));
    let names = [
        "Luffy.exe",
        "Luffy.Dev.exe",
        "Luffy.Launcher.exe",
        "luffy-validator.exe",
        "luffy-gpu-check.exe",
    ];
    let mut executables = Vec::new();
    for name in names {
        let candidates: Vec<PathBuf> = [
            exe_dir.as_deref().map(|d| d.join(name)),
            Some(Path::new("dist/Luffy-win64").join(name)),
            Some(Path::new("target/release").join(name)),
            Some(Path::new("target/diag").join(name)),
        ]
        .into_iter()
        .flatten()
        .collect();
        let found = candidates.into_iter().find(|p| p.is_file());
        if let Some(p) = found {
            let meta = std::fs::metadata(&p).ok();
            let hash = std::fs::read(&p).ok().map(|b| blake3::hash(&b).to_hex().to_string());
            executables.push(ExecutableStamp {
                name: name.into(),
                path: Some(p.display().to_string()),
                exists: true,
                sha256: hash,
                size_bytes: meta.map(|m| m.len()),
            });
        } else {
            executables.push(ExecutableStamp {
                name: name.into(),
                path: None,
                exists: false,
                sha256: None,
                size_bytes: None,
            });
        }
    }

    HostProvenance {
        adapter: ctx.adapter_name.clone(),
        vendor_id: "0x10DE / HW".into(),
        driver_version: ctx.driver_version.clone(),
        os_version: os_string(),
        vram_total_mb: ctx.dedicated_vram_bytes >> 20,
        sys_ram_total_mb: mem.map_or(0, |m| m.sys_total_ram_mb as u64),
        logical_cores: std::thread::available_parallelism().map_or(1, usize::from),
        dxr_tier: ctx.raytracing_tier,
        dxr_label: match ctx.raytracing_tier {
            t if t > D3D12_RAYTRACING_TIER_1_1.0 => "Tier 1.2 (SER/OMM + RayQuery + DXR)".into(),
            t if t == D3D12_RAYTRACING_TIER_1_1.0 => "Tier 1.1 (RayQuery + DXR)".into(),
            t if t >= 10 => "Tier 1.0 (DXR)".into(),
            _ => "Unsupported".into(),
        },
        sm_6_6: ctx.sm_6_6,
        wave_lane_min: ctx.wave_lane_min,
        debug_layer,
        git_commit,
        git_dirty,
        timestamp_utc: format!("epoch-{}", SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())),
        executables,
        effective_settings: extra_settings,
    }
}

fn git_state() -> (String, Option<bool>) {
    let commit = Command::new("git")
        .args(["rev-parse", "--short=12", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".into());
    let dirty = Command::new("git")
        .args(["status", "--porcelain"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| !o.stdout.is_empty());
    (commit, dirty)
}

fn os_string() -> String {
    Command::new("cmd")
        .args(["/c", "ver"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Windows x64".into())
}

pub fn write_all_formats(report: &ValidatorReport, out_dir: &Path, stem: &str) -> Result<(PathBuf, PathBuf, PathBuf)> {
    std::fs::create_dir_all(out_dir)?;
    let json_path = out_dir.join(format!("{stem}.json"));
    let csv_path = out_dir.join(format!("{stem}.csv"));
    let html_path = out_dir.join(format!("{stem}.html"));

    std::fs::write(&json_path, report.to_json().to_pretty())?;
    std::fs::write(&csv_path, render_csv(report))?;
    std::fs::write(&html_path, render_html(report))?;
    Ok((json_path, csv_path, html_path))
}

#[allow(clippy::too_many_arguments)]
pub fn export_diagnostic_bundle(
    report: &ValidatorReport,
    bundle_dir: &Path,
    presentmon_csv: Option<&Path>,
    validator_jsonl: Option<&Path>,
    runtime_log: Option<&Path>,
    markers_file: Option<&Path>,
) -> Result<PathBuf> {
    std::fs::create_dir_all(bundle_dir)?;
    let raw_dir = bundle_dir.join("raw");
    std::fs::create_dir_all(&raw_dir)?;

    std::fs::write(bundle_dir.join("report.json"), report.to_json().to_pretty())?;
    std::fs::write(bundle_dir.join("summary.csv"), render_csv(report))?;
    std::fs::write(bundle_dir.join("report.html"), render_html(report))?;
    std::fs::write(bundle_dir.join("bottlenecks.json"), render_bottlenecks_json(report))?;
    std::fs::write(bundle_dir.join("bottlenecks.md"), render_bottlenecks_md(report))?;
    std::fs::write(bundle_dir.join("effective-config.json"), report.host.to_json().to_pretty())?;

    let _ = crate::profiles::write_console_reference_template("series-s", &bundle_dir.join("series-s-reference-template.json"));
    let _ = crate::profiles::write_console_reference_template("series-x", &bundle_dir.join("series-x-reference-template.json"));
    let _ = crate::image_cmp::write_image_meta_template(&bundle_dir.join("image-meta-template.json"));

    for (dst_name, src) in [
        ("presentmon.csv", presentmon_csv),
        ("validator-telemetry.jsonl", validator_jsonl),
        ("runtime.log", runtime_log),
        ("markers.json", markers_file),
    ] {
        if let Some(p) = src
            && p.is_file()
        {
            let _ = std::fs::copy(p, raw_dir.join(dst_name));
        }
    }
    if let Some(hm) = report
        .image_comparison
        .as_ref()
        .and_then(|ic| ic.heatmap_path.as_deref())
    {
        let p = Path::new(hm);
        if p.is_file() {
            let _ = std::fs::copy(p, raw_dir.join("heatmap-diff.png"));
        }
    }
    Ok(bundle_dir.to_path_buf())
}

fn render_bottlenecks_json(r: &ValidatorReport) -> String {
    let items: Vec<crate::json::Json> = r
        .performance
        .ranked_bottlenecks
        .iter()
        .map(crate::model::BottleneckEntry::to_json)
        .collect();
    crate::json::Json::obj(vec![
        ("runId", crate::json::Json::Str(r.run_id.clone())),
        ("diagnosis", crate::json::Json::Str(r.performance.world_low_fps_diagnosis.clone())),
        ("isPerFrame", crate::json::Json::Bool(r.performance.is_per_frame)),
        ("renderedFps", crate::json::opt_f64(r.performance.rendered_fps)),
        ("presentedFps", crate::json::opt_f64(r.performance.presented_fps)),
        ("displayedFps", crate::json::opt_f64(r.performance.displayed_fps)),
        ("generatedFps", crate::json::opt_f64(r.performance.generated_fps)),
        ("rankedBottlenecks", crate::json::Json::Arr(items)),
        (
            "gpuPasses",
            crate::json::Json::Arr(
                r.performance
                    .gpu_passes
                    .iter()
                    .map(crate::model::GpuPassTiming::to_json)
                    .collect(),
            ),
        ),
    ])
    .to_pretty()
}

fn render_bottlenecks_md(r: &ValidatorReport) -> String {
    let mut s = format!("# Luffy Diagnostic Bottleneck Analysis ({})\n\n", r.run_id);
    let _ = writeln!(s, "**Diagnosis:** {}\n", r.performance.world_low_fps_diagnosis);
    if !r.performance.categories.is_empty() {
        s.push_str("## Gameplay vs Non-Gameplay Categories\n\n| Category | World? | Samples | Rendered FPS | Presented FPS | Displayed FPS | Generated FPS | Avg ms | P95 ms | 1% Low |\n|---|---|---:|---:|---:|---:|---:|---:|---:|---:|\n");
        for c in &r.performance.categories {
            let f = |v: Option<f64>| v.map_or_else(|| "Unverified".into(), |x| format!("{x:.2}"));
            let _ = writeln!(
                s,
                "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                c.category,
                if c.exclude_from_world { "Excluded" } else { "Included" },
                c.sample_count,
                f(c.rendered_fps),
                f(c.presented_fps),
                f(c.displayed_fps),
                f(c.generated_fps),
                f(c.avg_frame_ms),
                f(c.p95_frame_ms),
                f(c.low_1_pct_fps),
            );
        }
        s.push('\n');
    }
    if !r.performance.ranked_bottlenecks.is_empty() {
        s.push_str("## Ranked Bottlenecks (by ms/frame)\n\n| Rank | Category | Measured ms | % of 33.33ms | Evidence |\n|---:|---|---:|---:|---|\n");
        for b in &r.performance.ranked_bottlenecks {
            let _ = writeln!(
                s,
                "| #{} | {} | {:.2} ms | {:.1}% | {} |",
                b.rank, b.category, b.measured_ms, b.pct_of_33ms_budget, b.evidence
            );
        }
        s.push('\n');
    }
    s
}

pub fn write_diff_formats(diff: &BuildDiffReport, out_dir: &Path, stem: &str) -> Result<(PathBuf, PathBuf, PathBuf)> {
    std::fs::create_dir_all(out_dir)?;
    let json_path = out_dir.join(format!("{stem}.json"));
    let csv_path = out_dir.join(format!("{stem}.csv"));
    let html_path = out_dir.join(format!("{stem}.html"));

    std::fs::write(&json_path, diff.to_json().to_pretty())?;
    let mut csv = String::from("category,metric,baseline,candidate,delta,verdict\n");
    for d in &diff.deltas {
        let _ = writeln!(
            csv,
            "{},{},{},{},{},{}",
            csv_cell(&d.category),
            csv_cell(&d.metric),
            csv_cell(&d.baseline),
            csv_cell(&d.candidate),
            csv_cell(&d.delta),
            csv_cell(&d.verdict)
        );
    }
    std::fs::write(&csv_path, csv)?;
    std::fs::write(&html_path, render_diff_html(diff))?;
    Ok((json_path, csv_path, html_path))
}

fn render_csv(r: &ValidatorReport) -> String {
    let mut out = String::from("section,id,name,status,expected,measured,duration_ms\n");
    for c in r.graphics.tests.iter().chain(r.ray_tracing.checks.iter()) {
        let _ = writeln!(
            out,
            "{},{},{},{},{},{},{:.3}",
            csv_cell(&c.category),
            csv_cell(&c.id),
            csv_cell(&c.name),
            c.status.as_str(),
            csv_cell(&c.expected),
            csv_cell(&c.measured),
            c.duration_ms
        );
    }
    let _ = writeln!(
        out,
        "Memory,vram_budget,DXGI VRAM Budget / Dedicated / Shared,{},< {:.0} MiB,{:.1} / {:.1} / {:.1} MiB,0",
        r.memory.stress_status.as_str(),
        r.memory.cardmem_target_mb,
        r.memory.dxgi_budget_mb,
        r.memory.dedicated_used_mb,
        r.memory.shared_used_mb
    );
    let _ = writeln!(
        out,
        "Pipelines,pipeline_discovery,Discovered / Unique / Drawn vs Speculative,info,minimized bloat,{} / {} / {} vs {},0",
        r.pipelines.total_discovered,
        r.pipelines.unique_keys,
        r.pipelines.required_drawn_or_compute,
        r.pipelines.speculative_unused
    );
    for c in &r.performance.categories {
        let _ = writeln!(
            out,
            "PerfCategory,{},{},{},{},{},{:.2}",
            csv_cell(&c.category),
            csv_cell(if c.exclude_from_world { "Excluded from world FPS" } else { "World gameplay" }),
            if c.is_per_frame { "per-frame" } else { "coarse" },
            "30.0 FPS / 33.33 ms",
            csv_cell(&format!(
                "ren={:.1} pres={:.1} disp={:.1} gen={:.1}",
                c.rendered_fps.unwrap_or(0.0),
                c.presented_fps.unwrap_or(0.0),
                c.displayed_fps.unwrap_or(0.0),
                c.generated_fps.unwrap_or(0.0)
            )),
            c.avg_frame_ms.unwrap_or(0.0)
        );
    }
    for b in &r.performance.ranked_bottlenecks {
        let _ = writeln!(
            out,
            "Bottleneck,rank_{},{},measured,<33.33ms,{},{:.3}",
            b.rank,
            csv_cell(&b.category),
            csv_cell(&b.evidence),
            b.measured_ms
        );
    }
    out
}

fn csv_cell(s: &str) -> String {
    if s.contains([',', '"', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_owned()
    }
}

fn esc_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn render_html(r: &ValidatorReport) -> String {
    let mut checks_rows = String::new();
    for c in r.graphics.tests.iter().chain(r.ray_tracing.checks.iter()) {
        let cls = match c.status {
            TestStatus::Pass => "pass",
            TestStatus::Fail => "fail",
            TestStatus::Unverified => "unver",
        };
        let _ = writeln!(
            checks_rows,
            "<tr><td>{}</td><td>{}</td><td class=\"{cls}\">{}</td><td>{}</td><td>{}</td><td>{:.2} ms</td></tr>",
            esc_html(&c.category),
            esc_html(&c.name),
            c.status.as_str().to_uppercase(),
            esc_html(&c.expected),
            esc_html(&c.measured),
            c.duration_ms
        );
    }

    let rt_bars = render_bar_svg(
        "Ray-Tracing GPU Pass Durations (ms)",
        &[
            ("BLAS Build", r.ray_tracing.blas_build_ms),
            ("TLAS Build", r.ray_tracing.tlas_build_ms),
            ("TLAS Update", r.ray_tracing.tlas_update_ms),
            ("RayQuery", r.ray_tracing.rayquery_dispatch_ms),
            ("Denoiser", r.ray_tracing.temporal_denoise_ms),
        ],
    );
    let vram_pct = if r.memory.dxgi_budget_mb > 0.0 {
        (r.memory.dedicated_used_mb * 100.0 / r.memory.dxgi_budget_mb).min(100.0)
    } else {
        0.0
    };

    let cat_rows: String = r
        .performance
        .categories
        .iter()
        .map(|c| {
            let f = |v: Option<f64>| v.map_or_else(|| "Unverified".into(), |x| format!("{x:.1}"));
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                esc_html(&c.category),
                if c.exclude_from_world { "No (Excluded)" } else { "Yes" },
                c.sample_count,
                f(c.rendered_fps),
                f(c.presented_fps),
                f(c.displayed_fps),
                f(c.generated_fps),
                c.avg_frame_ms.map_or_else(|| "Unverified".into(), |x| format!("{x:.2} ms")),
            )
        })
        .collect();
    let bn_rows: String = r
        .performance
        .ranked_bottlenecks
        .iter()
        .map(|b| {
            format!(
                "<tr><td>#{}</td><td>{}</td><td>{:.2} ms</td><td>{:.1}%</td><td>{}</td></tr>",
                b.rank,
                esc_html(&b.category),
                b.measured_ms,
                b.pct_of_33ms_budget,
                esc_html(&b.evidence)
            )
        })
        .collect();

    format!(
        r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Luffy Validator Report - {id}</title>
<style>
body{{background:#0c0b0a;color:#eee8df;font-family:system-ui,sans-serif;max-width:1100px;margin:24px auto;padding:0 16px}}
h1,h2{{color:#f5a623}} .grid{{display:grid;grid-template-columns:repeat(auto-fit,minmax(210px,1fr));gap:12px;margin:16px 0}}
.card{{background:#171513;border:1px solid #2b2621;border-radius:10px;padding:14px}}
table{{width:100%;border-collapse:collapse;margin:12px 0;font-size:13px}}
th,td{{border-bottom:1px solid #2b2621;padding:8px;text-align:left}} th{{color:#b8afa4}}
.pass{{color:#39d353;font-weight:700}} .fail{{color:#ff5d5d;font-weight:700}} .unver{{color:#f5a623;font-weight:700}}
.bar-wrap{{background:#24201c;border-radius:6px;height:14px;overflow:hidden}}
.bar-fill{{background:#f5a623;height:100%;width:{vram_pct:.1}%}}
</style></head><body>
<h1>Luffy Accuracy &amp; Performance Validator Report</h1>
<p>Run ID: <b>{id}</b> | Mode: <b>{mode}</b> | Adapter: <b>{adapter}</b> | Driver: <b>{drv}</b> | Commit: <b>{git}</b> | {dxr}</p>
<div class="grid">
  <div class="card"><div>Graphics Checks</div><h2>{gp} Pass / {gf} Fail / {gu} Unverified</h2></div>
  <div class="card"><div>Synthetic DXR test</div><h2>Req:{rq} Sup:{sp} Act:{ac} Val:{va}</h2></div>
  <div class="card"><div>VRAM / DXGI Budget</div><h2>{vu:.0} / {vb:.0} MiB</h2><div class="bar-wrap"><div class="bar-fill"></div></div></div>
  <div class="card"><div>Performance (33.33ms Target)</div><h2>{fps}</h2><div>{bn}</div></div>
</div>
<p><b>Diagnosis:</b> {diag}</p>
{rt_bars}
<h2>Gameplay Performance Categories (Menus &amp; Loading Excluded From World FPS)</h2>
<table><thead><tr><th>Category</th><th>World?</th><th>Samples</th><th>Rendered</th><th>Presented</th><th>Displayed</th><th>Generated</th><th>Avg Frame</th></tr></thead><tbody>{cat_rows}</tbody></table>
<h2>Ranked Bottlenecks (ms/frame)</h2>
<table><thead><tr><th>Rank</th><th>Bottleneck</th><th>Measured</th><th>% 33.33ms</th><th>Evidence</th></tr></thead><tbody>{bn_rows}</tbody></table>
<h2>Pipeline Compilation Summary</h2>
<p>Discovered: <b>{pd}</b> | Unique Keys: <b>{pu}</b> | Required/Compute: <b>{pr}</b> | Speculative: <b>{ps}</b> | Cached Blobs: <b>{pb}</b> ({pbm:.1} MiB)</p>
<p>{p88}</p>
<h2>Checks Table</h2>
<table><thead><tr><th>Category</th><th>Test</th><th>Status</th><th>Expected</th><th>Measured</th><th>Duration</th></tr></thead>
<tbody>{checks_rows}</tbody></table>
<h2>Unverified / Untested Scope</h2>
<ul>{untested}</ul>
</body></html>"#,
        id = esc_html(&r.run_id),
        mode = esc_html(r.mode.as_str()),
        adapter = esc_html(&r.host.adapter),
        drv = esc_html(&r.host.driver_version),
        git = esc_html(&r.host.git_commit),
        dxr = esc_html(&r.host.dxr_label),
        gp = r.graphics.passed,
        gf = r.graphics.failed,
        gu = r.graphics.unverified,
        rq = r.ray_tracing.rt_requested,
        sp = r.ray_tracing.rt_supported,
        ac = r.ray_tracing.rt_active,
        va = r.ray_tracing.rt_output_validated,
        vu = r.memory.dedicated_used_mb,
        vb = r.memory.dxgi_budget_mb,
        fps = r.performance.rendered_fps.map_or_else(|| "Unverified (no live capture)".into(), |v| format!("{v:.1} rendered FPS")),
        bn = esc_html(&r.performance.bottleneck),
        diag = esc_html(&r.performance.world_low_fps_diagnosis),
        cat_rows = if cat_rows.is_empty() { "<tr><td colspan=\"8\">No live gameplay samples captured yet.</td></tr>".into() } else { cat_rows },
        bn_rows = if bn_rows.is_empty() { "<tr><td colspan=\"5\">No measured runtime bottlenecks yet.</td></tr>".into() } else { bn_rows },
        pd = r.pipelines.total_discovered,
        pu = r.pipelines.unique_keys,
        pr = r.pipelines.required_drawn_or_compute,
        ps = r.pipelines.speculative_unused,
        pb = r.pipelines.cached_blobs_count,
        pbm = r.pipelines.cached_blobs_mb,
        p88 = esc_html(&r.pipelines.root_cause_88497),
        checks_rows = checks_rows,
        untested = r.untested_areas.iter().map(|u| format!("<li>{}</li>", esc_html(u))).collect::<String>(),
    )
}

fn render_diff_html(d: &BuildDiffReport) -> String {
    let mut rows = String::new();
    for x in &d.deltas {
        let cls = match x.verdict.as_str() {
            "improvement" => "pass",
            "regression" => "fail",
            _ => "unver",
        };
        let _ = writeln!(
            rows,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td class=\"{cls}\">{}</td></tr>",
            esc_html(&x.category),
            esc_html(&x.metric),
            esc_html(&x.baseline),
            esc_html(&x.candidate),
            esc_html(&x.delta),
            esc_html(&x.verdict)
        );
    }
    format!(
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Luffy Build Diff</title>
<style>body{{background:#0c0b0a;color:#eee8df;font-family:system-ui,sans-serif;max-width:1050px;margin:24px auto;padding:0 16px}}
table{{width:100%;border-collapse:collapse}}th,td{{border-bottom:1px solid #2b2621;padding:8px;text-align:left}}
.pass{{color:#39d353}}.fail{{color:#ff5d5d}}.unver{{color:#f5a623}}</style></head>
<body><h1>Luffy Build Regression Comparison — Verdict: {}</h1>
<p>Baseline ({}) vs Candidate ({}) | Regressions: {} | Improvements: {}</p>
<table><thead><tr><th>Category</th><th>Metric</th><th>Baseline</th><th>Candidate</th><th>Delta</th><th>Verdict</th></tr></thead>
<tbody>{}</tbody></table></body></html>"#,
        esc_html(&d.overall_verdict),
        esc_html(&d.baseline_commit),
        esc_html(&d.candidate_commit),
        d.regressions,
        d.improvements,
        rows
    )
}

fn render_bar_svg(title: &str, bars: &[(&str, f64)]) -> String {
    let max = bars.iter().map(|b| b.1).fold(0.01f64, f64::max);
    let h = 40 + bars.len() * 28;
    let mut items = String::new();
    for (i, (label, val)) in bars.iter().enumerate() {
        let y = 34 + i * 28;
        let w = (val / max * 420.0).max(2.0);
        let _ = writeln!(
            items,
            "<text x=\"8\" y=\"{}\" fill=\"#eee8df\" font-size=\"12\">{}</text>\
             <rect x=\"190\" y=\"{}\" width=\"{w:.1}\" height=\"16\" rx=\"3\" fill=\"#f5a623\"/>\
             <text x=\"{:.1}\" y=\"{}\" fill=\"#b8afa4\" font-size=\"12\">{val:.3} ms</text>",
            y + 12,
            esc_html(label),
            y,
            198.0 + w,
            y + 12
        );
    }
    format!("<svg width=\"700\" height=\"{h}\" style=\"background:#171513;border:1px solid #2b2621;border-radius:10px;margin:10px 0\"><text x=\"10\" y=\"20\" fill=\"#f5a623\" font-size=\"14\" font-weight=\"bold\">{}</text>{items}</svg>", esc_html(title))
}
