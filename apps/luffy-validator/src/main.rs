mod graphics;
mod image_cmp;
mod json;
mod matrix;
mod memory;
mod model;
mod perf;
mod pipelines;
mod profiles;
mod regression;
mod report;
mod rt_validator;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
use luffy_gpu_check::d3d::GpuCtx;

use crate::model::{ValidatorMode, ValidatorReport};

#[derive(Parser)]
#[command(
    name = "luffy-validator",
    version,
    about = "Luffy Phase 3: Xbox Accuracy and NVIDIA RTX D3D12/DXR Performance Validator"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Cmd>,
}

#[derive(Clone, Copy, ValueEnum)]
enum CliMode {
    Standalone,
    Live,
    Reference,
}

impl From<CliMode> for ValidatorMode {
    fn from(m: CliMode) -> Self {
        match m {
            CliMode::Standalone => ValidatorMode::StandaloneGpu,
            CliMode::Live => ValidatorMode::LiveRuntime,
            CliMode::Reference => ValidatorMode::XboxReference,
        }
    }
}

#[derive(Subcommand)]
enum Cmd {
    /// Run full validator suite (graphics, DXR, pipelines, memory, performance).
    Run {
        #[arg(long, value_enum, default_value_t = CliMode::Standalone)]
        mode: CliMode,
        #[arg(long)]
        debug_layer: bool,
        #[arg(long)]
        cache_dir: Option<PathBuf>,
        #[arg(long)]
        game_dir: Option<PathBuf>,
        #[arg(long)]
        shader_replace: Option<PathBuf>,
        #[arg(long)]
        runtime_exe: Option<PathBuf>,
        #[arg(long)]
        log: Option<PathBuf>,
        #[arg(long)]
        validator_log: Option<PathBuf>,
        #[arg(long)]
        presentmon_csv: Option<PathBuf>,
        #[arg(long)]
        reference_profile: Option<PathBuf>,
        #[arg(long)]
        ref_image: Option<PathBuf>,
        #[arg(long)]
        capture_image: Option<PathBuf>,
        #[arg(long)]
        ref_meta: Option<PathBuf>,
        #[arg(long)]
        cap_meta: Option<PathBuf>,
        #[arg(long)]
        bench_pipelines: bool,
        #[arg(long)]
        matrix: bool,
        #[arg(long)]
        execute_matrix: bool,
        #[arg(long)]
        out_dir: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Print Xbox Series S/X and Luffy Accuracy/Performance reference profiles.
    Profiles {
        #[arg(long)]
        reference_profile: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Analyze Luffy shader/pipeline disk caches and optional isolated cold/warm PSO benchmark.
    Pipelines {
        #[arg(long)]
        cache_dir: Option<PathBuf>,
        #[arg(long)]
        log: Option<PathBuf>,
        #[arg(long)]
        validator_log: Option<PathBuf>,
        #[arg(long)]
        bench: bool,
        #[arg(long)]
        json: bool,
    },
    /// Compare an Xbox reference screenshot and a Luffy capture with mismatch guards and heatmap.
    CompareImages {
        reference: PathBuf,
        capture: PathBuf,
        #[arg(long)]
        ref_meta: Option<PathBuf>,
        #[arg(long)]
        cap_meta: Option<PathBuf>,
        #[arg(long)]
        heatmap_out: Option<PathBuf>,
        #[arg(long)]
        json_out: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Compare matched temporal sequences of reference and capture screenshots.
    CompareSequences {
        ref_dir: PathBuf,
        cap_dir: PathBuf,
        #[arg(long)]
        heatmap_dir: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Compare two saved Luffy Validator JSON reports for regressions.
    CompareBuilds {
        baseline: PathBuf,
        candidate: PathBuf,
        #[arg(long)]
        out_dir: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Run performance & frame pacing analysis (PresentMon CSV, logs, tools check).
    Perf {
        #[arg(long)]
        presentmon_csv: Option<PathBuf>,
        #[arg(long)]
        log: Option<PathBuf>,
        #[arg(long)]
        validator_log: Option<PathBuf>,
        #[arg(long, default_value_t = 120)]
        synthetic_frames: usize,
        #[arg(long)]
        json: bool,
    },
    /// Plan or execute isolated benchmark matrix across resolutions, consoles, RT and upscalers.
    Matrix {
        #[arg(long)]
        execute: bool,
        #[arg(long)]
        full_plan: bool,
        #[arg(long)]
        runtime_exe: Option<PathBuf>,
        #[arg(long)]
        game_dir: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Open Luffy WaveLauncher GUI on the Validator tab.
    Gui,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        None => run_suite(
            ValidatorMode::StandaloneGpu,
            false,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            true,
            false,
            false,
            None,
            false,
        ),
        Some(Cmd::Run {
            mode,
            debug_layer,
            cache_dir,
            game_dir,
            shader_replace,
            runtime_exe,
            log,
            validator_log,
            presentmon_csv,
            reference_profile,
            ref_image,
            capture_image,
            ref_meta,
            cap_meta,
            bench_pipelines,
            matrix,
            execute_matrix,
            out_dir,
            json,
        }) => run_suite(
            mode.into(),
            debug_layer,
            cache_dir,
            game_dir,
            shader_replace,
            runtime_exe,
            log,
            validator_log,
            presentmon_csv,
            reference_profile,
            ref_image,
            capture_image,
            ref_meta,
            cap_meta,
            bench_pipelines,
            matrix,
            execute_matrix,
            out_dir,
            json,
        ),
        Some(Cmd::Profiles { reference_profile, json }) => {
            let list = profiles::build_profiles(reference_profile.as_deref())?;
            if json {
                let arr = json::Json::Arr(list.iter().map(model::ReferenceProfile::to_json).collect());
                println!("{}", arr.to_pretty());
            } else {
                for p in list {
                    println!("=== {} ===", p.name);
                    for f in p.fields {
                        println!("  {:28} : {:42} [{}]", f.label, f.value, f.provenance.as_str());
                    }
                }
            }
            Ok(())
        }
        Some(Cmd::Pipelines { cache_dir, log, validator_log, bench, json }) => {
            let ctx = GpuCtx::new(false)?;
            let rep = pipelines::run_all(
                &ctx,
                cache_dir.as_deref(),
                log.as_deref(),
                validator_log.as_deref(),
                bench,
            );
            if json {
                println!("{}", rep.to_json().to_pretty());
            } else {
                println!(
                    "Discovered={} Unique={} Duplicate={} Graphics={} Mesh={} Compute={} Required={} Speculative={} Blobs={} ({:.1} MiB)",
                    rep.total_discovered,
                    rep.unique_keys,
                    rep.duplicate_requests,
                    rep.graphics_pipelines,
                    rep.mesh_pipelines,
                    rep.compute_pipelines,
                    rep.required_drawn_or_compute,
                    rep.speculative_unused,
                    rep.cached_blobs_count,
                    rep.cached_blobs_mb
                );
                println!("{}", rep.root_cause_88497);
            }
            Ok(())
        }
        Some(Cmd::CompareImages {
            reference,
            capture,
            ref_meta,
            cap_meta,
            heatmap_out,
            json_out,
            json,
        }) => {
            let rm = image_cmp::load_metadata(ref_meta.as_deref(), &reference);
            let cm = image_cmp::load_metadata(cap_meta.as_deref(), &capture);
            let res = image_cmp::compare_images(
                &reference,
                &capture,
                rm.as_ref(),
                cm.as_ref(),
                heatmap_out.as_deref(),
            )?;
            let jtxt = res.to_json().to_pretty();
            if let Some(p) = json_out {
                std::fs::write(p, &jtxt)?;
            }
            if json {
                println!("{jtxt}");
            } else if res.condition_mismatch {
                println!("MISMATCHED CAPTURE CONDITIONS: {}", res.mismatch_reasons.join("; "));
            } else {
                println!(
                    "PSNR={:.2} dB SSIM={:.4} MS-SSIM={:.4} Hist={:.4} Edge={:.4} Black={} Strip={:.4} Band={:.4}",
                    res.psnr_db.unwrap_or(0.0),
                    res.ssim.unwrap_or(0.0),
                    res.ms_ssim.unwrap_or(0.0),
                    res.histogram_similarity.unwrap_or(0.0),
                    res.edge_similarity.unwrap_or(0.0),
                    res.capture_black_frame,
                    res.capture_vertical_striping,
                    res.capture_horizontal_banding
                );
            }
            Ok(())
        }
        Some(Cmd::CompareSequences {
            ref_dir,
            cap_dir,
            heatmap_dir,
            json,
        }) => {
            let seq = image_cmp::compare_sequences(&ref_dir, &cap_dir, heatmap_dir.as_deref())?;
            if json {
                println!("{}", seq.to_json().to_pretty());
            } else {
                println!(
                    "Sequence Pairs={} Mismatched={} MeanPSNR={:.2} dB MinSSIM={:.4} MinMS-SSIM={:.4} Black={}",
                    seq.pairs,
                    seq.mismatched,
                    seq.mean_psnr_db.unwrap_or(0.0),
                    seq.min_ssim.unwrap_or(0.0),
                    seq.min_ms_ssim.unwrap_or(0.0),
                    seq.black_frames
                );
            }
            Ok(())
        }
        Some(Cmd::CompareBuilds { baseline, candidate, out_dir, json }) => {
            let diff = regression::compare_reports(&baseline, &candidate)?;
            if let Some(dir) = out_dir {
                let _ = report::write_diff_formats(&diff, &dir, "build-comparison");
            }
            if json {
                println!("{}", diff.to_json().to_pretty());
            } else {
                println!(
                    "Verdict={} | Regressions={} | Improvements={}",
                    diff.overall_verdict, diff.regressions, diff.improvements
                );
                for d in &diff.deltas {
                    println!("  [{}] {:30} {} -> {} ({})", d.verdict, d.metric, d.baseline, d.candidate, d.delta);
                }
            }
            Ok(())
        }
        Some(Cmd::Perf { presentmon_csv, log, validator_log, synthetic_frames, json }) => {
            let ctx = GpuCtx::new(false)?;
            let rep = perf::run_all(
                &ctx,
                presentmon_csv.as_deref(),
                log.as_deref(),
                validator_log.as_deref(),
                synthetic_frames,
            );
            if json {
                println!("{}", rep.to_json().to_pretty());
            } else {
                println!("Status={:?} | Source={} | Bottleneck={}", rep.status, rep.source_kind, rep.bottleneck);
                println!("Synthetic Queue Submit Avg: {:.3} ms ({} frames)", rep.synthetic_avg_submit_ms, rep.synthetic_queue_frames);
            }
            Ok(())
        }
        Some(Cmd::Matrix { execute, full_plan, runtime_exe, game_dir, json }) => {
            let ctx = GpuCtx::new(false)?;
            let rep = matrix::run_matrix(&ctx, execute, full_plan, runtime_exe.as_deref(), game_dir.as_deref());
            if json {
                println!("{}", rep.to_json().to_pretty());
            } else {
                println!("Matrix Executed={} | Total Cells={}", rep.executed, rep.total_cells);
                for c in rep.cells.iter().take(12) {
                    println!("  {} -> {:?} ({})", c.id, c.status, c.detail);
                }
            }
            Ok(())
        }
        Some(Cmd::Gui) => open_launcher_gui(),
    }
}

fn open_launcher_gui() -> Result<()> {
    let exe_dir = std::env::current_exe()?.parent().map(PathBuf::from).unwrap_or_default();
    let cand = [
        exe_dir.join("Luffy.Launcher.exe"),
        PathBuf::from("dist/Luffy-win64/Luffy.Launcher.exe"),
    ]
    .into_iter()
    .find(|p| p.is_file())
    .ok_or_else(|| anyhow::anyhow!("Could not locate Luffy.Launcher.exe"))?;
    Command::new(cand).arg("--tab").arg("Validator").spawn()?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn run_suite(
    mode: ValidatorMode,
    debug_layer: bool,
    cache_dir: Option<PathBuf>,
    game_dir: Option<PathBuf>,
    shader_replace: Option<PathBuf>,
    runtime_exe: Option<PathBuf>,
    log: Option<PathBuf>,
    validator_log: Option<PathBuf>,
    presentmon_csv: Option<PathBuf>,
    reference_profile: Option<PathBuf>,
    ref_image: Option<PathBuf>,
    capture_image: Option<PathBuf>,
    ref_meta: Option<PathBuf>,
    cap_meta: Option<PathBuf>,
    bench_pipelines: bool,
    include_matrix: bool,
    execute_matrix: bool,
    out_dir: Option<PathBuf>,
    json_stdout: bool,
) -> Result<()> {
    let ctx = GpuCtx::new(debug_layer)?;
    let mut settings_map = BTreeMap::new();
    settings_map.insert("mode".into(), mode.as_str().into());
    settings_map.insert("upscaler_accuracy_default".into(), "off (Title TAAU)".into());
    settings_map.insert("frame_generation_accuracy_default".into(), "off".into());
    settings_map.insert("ray_tracing_requested".into(), "true (hardware)".into());
    if let Some(c) = &cache_dir { settings_map.insert("cache_dir".into(), c.display().to_string()); }
    if let Some(g) = &game_dir { settings_map.insert("game_dir".into(), g.display().to_string()); }

    let host = report::collect_provenance(&ctx, debug_layer, settings_map);
    let profiles = profiles::build_profiles(reference_profile.as_deref())?;

    let cap_loaded = capture_image.as_ref().and_then(|p| {
        image_cmp::load_rgba(p).ok().map(|image| image_cmp::ImageCompareReportInput {
            path: p.display().to_string(),
            image,
        })
    });

    let graphics = graphics::run_all(&ctx, shader_replace.as_deref(), cap_loaded.as_ref());
    let ray_tracing = rt_validator::run_all(&ctx, true, log.as_deref());
    let pipelines = pipelines::run_all(
        &ctx,
        cache_dir.as_deref(),
        log.as_deref(),
        validator_log.as_deref(),
        bench_pipelines,
    );
    let memory = memory::run_all(&ctx, log.as_deref(), validator_log.as_deref());
    let performance = perf::run_all(
        &ctx,
        presentmon_csv.as_deref(),
        log.as_deref(),
        validator_log.as_deref(),
        60,
    );

    let image_comparison = if let (Some(ri), Some(ci)) = (&ref_image, &capture_image) {
        let hm = out_dir.as_ref().map(|d| d.join("heatmap-diff.png"));
        let rm = image_cmp::load_metadata(ref_meta.as_deref(), ri);
        let cm = image_cmp::load_metadata(cap_meta.as_deref(), ci);
        Some(image_cmp::compare_images(ri, ci, rm.as_ref(), cm.as_ref(), hm.as_deref())?)
    } else {
        None
    };

    let matrix = if include_matrix || execute_matrix {
        Some(matrix::run_matrix(
            &ctx,
            execute_matrix,
            false,
            runtime_exe.as_deref(),
            game_dir.as_deref(),
        ))
    } else {
        None
    };

    let mut untested = Vec::new();
    if log.is_none() && validator_log.is_none() && presentmon_csv.is_none() {
        untested.push("Live Luffy game-world frame pacing / 30 FPS stability (no runtime log or PresentMon CSV provided).".into());
        untested.push("Live gameplay ray-tracing reflections, shadows & BVH turnover (standalone GPU DXR passes passed, live title log absent).".into());
    }
    if image_comparison.is_none() {
        untested.push("Xbox screenshot pixel parity (no matched Xbox reference vs Luffy capture pair supplied).".into());
    }
    if cache_dir.is_none() {
        untested.push("On-disk 88,497 created-pipelines.bin inspection (no LARP_CACHE_DIR supplied).".into());
    }

    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let run_id = format!("luffy-val-{ts}");
    let rep = ValidatorReport {
        schema_version: 1,
        run_id: run_id.clone(),
        mode,
        host,
        profiles,
        graphics,
        ray_tracing,
        pipelines,
        memory,
        performance,
        image_comparison,
        matrix,
        untested_areas: untested,
    };

    if let Some(dir) = out_dir {
        let (jp, cp, hp) = report::write_all_formats(&rep, &dir, &run_id)?;
        if !json_stdout {
            println!("Saved JSON : {}", jp.display());
            println!("Saved CSV  : {}", cp.display());
            println!("Saved HTML : {}", hp.display());
        }
    }

    if json_stdout {
        println!("{}", rep.to_json().to_pretty());
    } else {
        println!(
            "=== Luffy Validator Summary ({}) ===\n\
             Adapter      : {} ({})\n\
             DXR          : {}\n\
             Graphics     : {} pass, {} fail, {} unverified\n\
             Ray Tracing  : req={} sup={} act={} val={}\n\
             VRAM         : {:.1} MiB used / {:.1} MiB DXGI budget (stress: {:?})\n\
             Performance  : {:?} | {}",
            rep.host.timestamp_utc,
            rep.host.adapter,
            rep.host.driver_version,
            rep.host.dxr_label,
            rep.graphics.passed,
            rep.graphics.failed,
            rep.graphics.unverified,
            rep.ray_tracing.rt_requested,
            rep.ray_tracing.rt_supported,
            rep.ray_tracing.rt_active,
            rep.ray_tracing.rt_output_validated,
            rep.memory.dedicated_used_mb,
            rep.memory.dxgi_budget_mb,
            rep.memory.stress_status,
            rep.performance.status,
            rep.performance.bottleneck
        );
    }
    if rep.graphics.failed > 0 || (rep.ray_tracing.rt_supported && !rep.ray_tracing.rt_output_validated) {
        anyhow::bail!("One or more validator checks failed");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_standalone_gpu_dxr_memory_pipeline_and_report_roundtrip() {
        let dir = std::env::temp_dir().join(format!("luffy_val_full_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        run_suite(
            ValidatorMode::StandaloneGpu,
            false,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            true,
            true,
            false,
            Some(dir.clone()),
            true,
        )
        .unwrap();
        let files: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();
        assert!(files.iter().any(|p| p.extension().is_some_and(|e| e == "json")));
        assert!(files.iter().any(|p| p.extension().is_some_and(|e| e == "csv")));
        assert!(files.iter().any(|p| p.extension().is_some_and(|e| e == "html")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
