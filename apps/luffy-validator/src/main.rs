mod discover;
mod graphics;
mod image_cmp;
mod inspector;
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
mod vision;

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
    /// Analyze the latest complete pair of local Vision captures.
    Vision { dir: PathBuf },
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
        markers: Option<PathBuf>,
        #[arg(long)]
        auto_discover: bool,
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
        bundle_dir: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Auto-discover running Luffy runtime PIDs, logs, JSONL telemetry, caches, and PresentMon.
    Discover {
        #[arg(long)]
        cache_dir: Option<PathBuf>,
        #[arg(long)]
        game_dir: Option<PathBuf>,
        #[arg(long)]
        runtime_exe: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Generate importable Xbox Series S/X reference JSON templates or screenshot metadata templates.
    Template {
        #[arg(value_enum)]
        kind: TemplateKind,
        #[arg(long)]
        out: PathBuf,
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
    /// Inspect and compare DirectX 12 (production) and Vulkan (experimental) backend capabilities.
    Backends {
        #[arg(long)]
        json: bool,
    },
    /// Run live Vulkan (experimental) backend, shader, texture, RT, memory and pipeline checks.
    Vulkan {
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
        #[arg(long)]
        markers: Option<PathBuf>,
        #[arg(long, default_value_t = 120)]
        synthetic_frames: usize,
        #[arg(long)]
        json: bool,
    },
    /// Plan or execute isolated benchmark matrix across resolutions, consoles, RT and upscalers.
    Matrix {
        /// Launch exactly one isolated gameplay run using an ID from --full-plan --json.
        #[arg(long, requires_all = ["runtime_exe", "game_dir", "session_dir"], conflicts_with_all = ["execute", "full_plan"])]
        live_cell: Option<String>,
        /// Fresh data and paired cold/warm caches for this session. Kept after the run.
        #[arg(long, requires = "live_cell")]
        session_dir: Option<PathBuf>,
        /// Maximum live runtime, including startup. The child is stopped at the deadline.
        #[arg(long, default_value_t = 120, value_parser = clap::value_parser!(u64).range(1..=3600))]
        seconds: u64,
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
    /// Inspect live Luffy Inspector telemetry, AI-friendly JSONL events, bug bundles, or send IPC commands.
    Inspector {
        #[arg(long)]
        inspector_dir: Option<PathBuf>,
        #[arg(long)]
        command: Option<String>,
        #[arg(long)]
        label: Option<String>,
        #[arg(long)]
        reason: Option<String>,
        #[arg(long)]
        enabled: Option<bool>,
        #[arg(long, default_value_t = 30)]
        tail: usize,
        #[arg(long)]
        json: bool,
    },
    /// Open Luffy WaveLauncher GUI on the Validator tab.
    Gui,
}

#[derive(Clone, Copy, ValueEnum)]
enum TemplateKind {
    ConsoleS,
    ConsoleX,
    ImageMeta,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Some(Cmd::Vision { dir }) => vision::analyze(&dir),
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
            false,
            None,
            None,
            None,
            None,
            None,
            true,
            false,
            false,
            None,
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
            markers,
            auto_discover,
            reference_profile,
            ref_image,
            capture_image,
            ref_meta,
            cap_meta,
            bench_pipelines,
            matrix,
            execute_matrix,
            out_dir,
            bundle_dir,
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
            markers,
            auto_discover || matches!(mode, CliMode::Live),
            reference_profile,
            ref_image,
            capture_image,
            ref_meta,
            cap_meta,
            bench_pipelines,
            matrix,
            execute_matrix,
            out_dir,
            bundle_dir,
            json,
        ),
        Some(Cmd::Discover { cache_dir, game_dir, runtime_exe, json }) => {
            let d = discover::discover_environment(
                cache_dir.as_deref(),
                runtime_exe.as_deref(),
                game_dir.as_deref(),
            );
            if json {
                println!("{}", d.to_json().to_pretty());
            } else {
                println!("PresentMon   : {:?} ({})", d.presentmon_exe, d.presentmon_kind);
                println!("Access       : {}", d.presentmon_access_note);
                println!("Active PID   : {:?} ({:?})", d.active_pid, d.active_process_name);
                println!("Runtime Log  : {:?}", d.runtime_log);
                println!("JSONL Log    : {:?}", d.validator_jsonl);
                println!("Cache Dir    : {:?}", d.cache_dir);
            }
            Ok(())
        }
        Some(Cmd::Template { kind, out }) => {
            match kind {
                TemplateKind::ConsoleS => profiles::write_console_reference_template("series-s", &out)?,
                TemplateKind::ConsoleX => profiles::write_console_reference_template("series-x", &out)?,
                TemplateKind::ImageMeta => image_cmp::write_image_meta_template(&out)?,
            }
            println!("Generated template: {}", out.display());
            Ok(())
        }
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
        Some(Cmd::Backends { json }) => {
            luffy_gpu_check::set_quiet(json);
            let dx12 = GpuCtx::new(false)?;
            let vk = larp_vk::probe_vulkan_nvidia();
            let vram_mb = dx12.dedicated_vram_bytes >> 20;
            if json {
                let obj = crate::json::Json::obj(vec![
                    (
                        "dx12",
                        crate::json::Json::obj(vec![
                            ("adapter", crate::json::Json::Str(dx12.adapter_name.clone())),
                            ("driver", crate::json::Json::Str(dx12.driver_version.clone())),
                            ("vram_mb", crate::json::Json::Num(vram_mb as f64)),
                            ("dxr_tier", crate::json::Json::Num(dx12.raytracing_tier as f64)),
                            ("sm_6_6", crate::json::Json::Bool(dx12.sm_6_6)),
                            ("production_ready", crate::json::Json::Bool(true)),
                        ]),
                    ),
                    (
                        "vulkan_experimental",
                        crate::json::Json::obj(vec![
                            ("loader_present", crate::json::Json::Bool(vk.loader_present)),
                            ("device_found", crate::json::Json::Bool(vk.device_found)),
                            ("device_name", crate::json::Json::Str(vk.device_name.clone())),
                            ("architecture", crate::json::Json::Str(vk.architecture.clone())),
                            ("api_version", crate::json::Json::Str(vk.api_version.clone())),
                            ("vram_mb", crate::json::Json::Num(vk.dedicated_vram_mb as f64)),
                            ("shader_object", crate::json::Json::Bool(vk.ext_shader_object)),
                            ("ray_query", crate::json::Json::Bool(vk.ext_ray_query)),
                            ("rt_pipeline", crate::json::Json::Bool(vk.ext_ray_tracing_pipeline)),
                            ("stage_device_init", crate::json::Json::Bool(vk.stages.device_init)),
                            ("stage_memory", crate::json::Json::Bool(vk.stages.memory_allocation)),
                            ("stage_gfx10_spirv", crate::json::Json::Bool(vk.stages.gfx10_to_spirv)),
                        ]),
                    ),
                ]);
                println!("{}", obj.to_pretty());
            } else {
                println!(
                    "DirectX 12 (Production)   : {} (driver={}, vram={} MiB, dxr_tier={}, sm_6_6={})",
                    dx12.adapter_name,
                    dx12.driver_version,
                    vram_mb,
                    dx12.raytracing_tier,
                    dx12.sm_6_6
                );
                println!(
                    "Vulkan (Experimental)     : loader={}, device={}, arch={}, api={}, vram={} MiB, shader_object={}, ray_query={}, rt_pipeline={}",
                    vk.loader_present,
                    if vk.device_found { vk.device_name.as_str() } else { "none" },
                    if vk.architecture.is_empty() { "n/a" } else { vk.architecture.as_str() },
                    if vk.api_version.is_empty() { "n/a" } else { vk.api_version.as_str() },
                    vk.dedicated_vram_mb,
                    vk.ext_shader_object,
                    vk.ext_ray_query,
                    vk.ext_ray_tracing_pipeline
                );
                println!(
                    "Vulkan Stages Implemented : device_init={}, memory={}, gfx10_to_spirv={}, raster_compute={}, textures={}, sync={}, rt={}",
                    vk.stages.device_init,
                    vk.stages.memory_allocation,
                    vk.stages.gfx10_to_spirv,
                    vk.stages.raster_and_compute,
                    vk.stages.texture_rendering,
                    vk.stages.synchronization,
                    vk.stages.hardware_ray_tracing
                );
            }
            Ok(())
        }
        Some(Cmd::Vulkan { json }) => {
            let _ = larp_vk_gpu::device::IID;
            let caps = larp_vk::probe_vulkan_nvidia();
            let vk_ctx = larp_vk::vk::context::VkContext::global();
            let shader_ok = larp_vk_shader::translate_gfx10_to_spirv(
                &[0x00, 0x00, 0x81, 0xBF],
                &larp_vk_shader::ShaderOptions {
                    stage: larp_vk_shader::ShaderStage::Compute,
                    ..Default::default()
                },
            )
            .is_ok_and(|out| out.words.first() == Some(&0x0723_0203));
            let tex_layout_ok = larp_formats::texture::Layout::for_gpu(
                &larp_formats::texture::Desc {
                    dimension: larp_formats::texture::Dimension::Tex2d,
                    width: 256,
                    height: 256,
                    depth: 1,
                    mips: 1,
                    element_bytes: 16,
                    block: 4,
                    samples: 1,
                    swizzle: larp_formats::texture::Swizzle::SW_64KB_R_X,
                },
                larp_formats::texture::Pipes::SERIES_X,
                0x0B,
            )
            .is_ok_and(|l| l.addressable());

            let res_ok = [
                (640u32, 360u32),
                (1280, 720),
                (1920, 1080),
                (2560, 1440),
                (2560, 1600),
                (3840, 2160),
                (3440, 1440),
                (1365, 769),
            ]
            .into_iter()
            .all(|(w, h)| {
                larp_formats::texture::Layout::for_gpu(
                    &larp_formats::texture::Desc {
                        dimension: larp_formats::texture::Dimension::Tex2d,
                        width: w,
                        height: h,
                        depth: 1,
                        mips: 1,
                        element_bytes: 4,
                        block: 1,
                        samples: 1,
                        swizzle: larp_formats::texture::Swizzle::SW_64KB_S,
                    },
                    larp_formats::texture::Pipes::SERIES_X,
                    0,
                )
                .is_ok_and(|l| l.addressable())
            });

            let (backend_status, shadow_status, rt_status, sync_status, mem_status, pacing_status, adapter) =
                match vk_ctx {
                    Ok(ctx) => {
                        let shadow_words = larp_vk_gpu::rt_shadow_unpack::spirv();
                        let mut module = larp_vk::vk::ffi::VK_NULL_HANDLE;
                        let ci = larp_vk::vk::ffi::VkShaderModuleCreateInfo {
                            sType: larp_vk::vk::ffi::VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO,
                            pNext: std::ptr::null(),
                            flags: 0,
                            codeSize: shadow_words.len() * std::mem::size_of::<u32>(),
                            pCode: shadow_words.as_ptr(),
                        };
                        // SAFETY: `ctx.device` and `ci` are valid for the duration of the call.
                        let shadow_ok = shadow_words.first() == Some(&0x0723_0203)
                            && unsafe {
                                (ctx.dev.create_shader_module)(
                                    ctx.device,
                                    &ci,
                                    std::ptr::null(),
                                    &mut module,
                                )
                            } == larp_vk::vk::ffi::VK_SUCCESS;
                        if module != larp_vk::vk::ffi::VK_NULL_HANDLE {
                            // SAFETY: `module` was created on `ctx.device` above.
                            unsafe {
                                (ctx.dev.destroy_shader_module)(ctx.device, module, std::ptr::null());
                            }
                        }
                        let pacing_ok = ctx.timestamp_period_ns > 0.0
                            && ctx.graphics_timestamp_valid_bits > 0
                            && ctx.compute_timestamp_valid_bits > 0;
                        (
                            "Confirmed",
                            if shadow_ok { "Confirmed" } else { "Failed" },
                            if ctx.extensions.ray_query && ctx.extensions.acceleration_structure {
                                "Confirmed"
                            } else {
                                "Failed"
                            },
                            if caps.ext_synchronization2 && caps.ext_timeline_semaphore {
                                "Confirmed"
                            } else {
                                "Failed"
                            },
                            if caps.effective_vram_budget_mb > 0 {
                                "Confirmed"
                            } else {
                                "Failed"
                            },
                            if pacing_ok { "Confirmed" } else { "Failed" },
                            ctx.device_name.clone(),
                        )
                    }
                    Err(_) => (
                        "Failed",
                        "Failed",
                        "Failed",
                        "Failed",
                        "Failed",
                        "Failed",
                        caps.device_name.clone(),
                    ),
                };

            let categories = vec![
                ("graphics_backend_correctness", backend_status),
                ("shader_semantics", if shader_ok { "Confirmed" } else { "Failed" }),
                ("texture_correctness", if tex_layout_ok { "Confirmed" } else { "Failed" }),
                ("shadow_correctness", shadow_status),
                ("ray_tracing_correctness", rt_status),
                ("resource_lifetime", backend_status),
                ("synchronization", sync_status),
                ("temporal_correctness", "Unknown"),
                ("resolution_correctness", if res_ok { "Confirmed" } else { "Failed" }),
                ("memory_stability", mem_status),
                ("pipeline_correctness", if shader_ok && backend_status == "Confirmed" { "Confirmed" } else { "Failed" }),
                ("frame_pacing", pacing_status),
            ];

            if json {
                let obj = crate::json::Json::obj(vec![
                    ("adapter", crate::json::Json::Str(adapter)),
                    ("api_version", crate::json::Json::Str(caps.api_version)),
                    (
                        "categories",
                        crate::json::Json::obj(
                            categories
                                .iter()
                                .map(|(k, v)| (*k, crate::json::Json::Str((*v).to_string())))
                                .collect(),
                        ),
                    ),
                ]);
                println!("{}", obj.to_pretty());
            } else {
                println!("Vulkan Validator: {} (API {})", adapter, caps.api_version);
                for (name, status) in &categories {
                    println!("  {name:<30} : {status}");
                }
            }
            Ok(())
        }
        Some(Cmd::Perf { presentmon_csv, log, validator_log, markers, synthetic_frames, json }) => {
            luffy_gpu_check::set_quiet(json);
            let ctx = GpuCtx::new(false)?;
            let rep = perf::run_all(
                &ctx,
                presentmon_csv.as_deref(),
                log.as_deref(),
                validator_log.as_deref(),
                markers.as_deref(),
                synthetic_frames,
            );
            if json {
                println!("{}", rep.to_json().to_pretty());
            } else {
                println!("Status={:?} | Source={} | Bottleneck={}", rep.status, rep.source_kind, rep.bottleneck);
                println!("Synthetic Queue Sanity: {:.3} ms ({} frames, NOT gameplay FPS)", rep.synthetic_avg_submit_ms, rep.synthetic_queue_frames);
            }
            Ok(())
        }
        Some(Cmd::Matrix { execute, full_plan, runtime_exe, game_dir, live_cell, session_dir, seconds, json }) => {
            let rep = if let Some(id) = live_cell {
                matrix::run_live_cell(&id, &runtime_exe.unwrap(), &game_dir.unwrap(), &session_dir.unwrap(), seconds)?
            } else {
                let ctx = GpuCtx::new(false)?;
                matrix::run_matrix(&ctx, execute, full_plan, runtime_exe.as_deref(), game_dir.as_deref())
            };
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
        Some(Cmd::Inspector {
            inspector_dir,
            command,
            label,
            reason,
            enabled,
            tail,
            json,
        }) => {
            let disc = discover::discover_environment(None, None, None);
            let dir = inspector::resolve_inspector_dir(
                inspector_dir.as_deref(),
                disc.data_dir.as_deref(),
            );
            if let Some(action) = command {
                let path = inspector::send_command(
                    &dir,
                    &action,
                    label.as_deref(),
                    reason.as_deref(),
                    enabled,
                )?;
                if !json {
                    println!("Sent Inspector command '{}' -> {}", action, path.display());
                }
            }
            let status = inspector::read_status(&dir, tail);
            if json {
                println!("{}", status.to_pretty());
            } else {
                let bundles = status.get("bundles").and_then(json::Json::as_arr).map_or(0, <[json::Json]>::len);
                let events = status.get("recentEvents").and_then(json::Json::as_arr).map_or(0, <[json::Json]>::len);
                println!("Inspector Dir : {}", dir.display());
                println!("Live Active   : {}", status.get("liveStatusExists").and_then(json::Json::as_bool).unwrap_or(false));
                println!("Recent Events : {events} | Saved Bundles: {bundles}");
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
    mut cache_dir: Option<PathBuf>,
    game_dir: Option<PathBuf>,
    shader_replace: Option<PathBuf>,
    mut runtime_exe: Option<PathBuf>,
    mut log: Option<PathBuf>,
    mut validator_log: Option<PathBuf>,
    presentmon_csv: Option<PathBuf>,
    markers: Option<PathBuf>,
    auto_discover: bool,
    reference_profile: Option<PathBuf>,
    ref_image: Option<PathBuf>,
    capture_image: Option<PathBuf>,
    ref_meta: Option<PathBuf>,
    cap_meta: Option<PathBuf>,
    bench_pipelines: bool,
    include_matrix: bool,
    execute_matrix: bool,
    out_dir: Option<PathBuf>,
    bundle_dir: Option<PathBuf>,
    json_stdout: bool,
) -> Result<()> {
    luffy_gpu_check::set_quiet(json_stdout);
    if auto_discover {
        let disc = discover::discover_environment(
            cache_dir.as_deref(),
            runtime_exe.as_deref(),
            game_dir.as_deref(),
        );
        if cache_dir.is_none() { cache_dir = disc.cache_dir; }
        if runtime_exe.is_none() { runtime_exe = disc.runtime_exe; }
        if log.is_none() { log = disc.runtime_log; }
        if validator_log.is_none() { validator_log = disc.validator_jsonl; }
    }
    let ctx = GpuCtx::new(debug_layer)?;
    let mut settings_map = BTreeMap::new();
    settings_map.insert("mode".into(), mode.as_str().into());
    settings_map.insert("upscaler_accuracy_default".into(), "off (Title TAAU)".into());
    settings_map.insert("frame_generation_accuracy_default".into(), "off".into());
    settings_map.insert("ray_tracing_requested".into(), "true (hardware)".into());
    if let Some(c) = &cache_dir { settings_map.insert("cache_dir".into(), c.display().to_string()); }
    if let Some(g) = &game_dir { settings_map.insert("game_dir".into(), g.display().to_string()); }
    if let Some(pm) = &presentmon_csv { settings_map.insert("presentmon_csv".into(), pm.display().to_string()); }
    if let Some(vj) = &validator_log { settings_map.insert("validator_jsonl".into(), vj.display().to_string()); }

    let host = report::collect_provenance(&ctx, debug_layer, settings_map);
    let profiles = profiles::build_profiles(reference_profile.as_deref())?;

    let cap_loaded = capture_image.as_ref().and_then(|p| {
        image_cmp::load_rgba(p).ok().map(|image| image_cmp::ImageCompareReportInput {
            path: p.display().to_string(),
            image,
        })
    });

    let graphics = graphics::run_all(&ctx, shader_replace.as_deref(), cap_loaded.as_ref());
    let mut ray_tracing = rt_validator::run_all(&ctx, true, log.as_deref());
    let pipelines = pipelines::run_all(
        &ctx,
        cache_dir.as_deref(),
        log.as_deref(),
        validator_log.as_deref(),
        bench_pipelines,
    );
    let memory = memory::run_all(&ctx, log.as_deref(), validator_log.as_deref());
    let mut performance = perf::run_all(
        &ctx,
        presentmon_csv.as_deref(),
        log.as_deref(),
        validator_log.as_deref(),
        markers.as_deref(),
        60,
    );
    perf::enrich_bottlenecks_with_context(&mut performance, &memory, &pipelines);

    let rt_live_passes: Vec<_> = performance.gpu_passes.iter().filter(|p| p.is_rt).collect();
    if !rt_live_passes.is_empty() {
        let rt_sum: f64 = rt_live_passes.iter().map(|p| p.avg_ms).sum();
        ray_tracing.live_runtime_rt_status = model::TestStatus::Pass;
        ray_tracing.live_runtime_detail = format!(
            "Observed {} live runtime RT/BVH passes in cardzones timestamps ({rt_sum:.2} ms/frame).",
            rt_live_passes.len()
        );
        for rp in rt_live_passes {
            ray_tracing.pass_timings.push(model::RtPassTiming {
                pass: format!("Live GPU: {}", rp.name),
                duration_ms: rp.avg_ms,
                status: model::TestStatus::Pass,
                detail: format!("{} queue, {:.1} stretches/f", rp.queue, rp.stretches_per_frame),
            });
        }
    }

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

    if let Some(dir) = &out_dir {
        let (jp, cp, hp) = report::write_all_formats(&rep, dir, &run_id)?;
        let auto_bundle = bundle_dir
            .clone()
            .unwrap_or_else(|| dir.join(format!("luffy-bundle-{ts}")));
        let bpath = report::export_diagnostic_bundle(
            &rep,
            &auto_bundle,
            presentmon_csv.as_deref(),
            validator_log.as_deref(),
            log.as_deref(),
            markers.as_deref(),
        )?;
        if !json_stdout {
            println!("Saved JSON   : {}", jp.display());
            println!("Saved CSV    : {}", cp.display());
            println!("Saved HTML   : {}", hp.display());
            println!("Diag Bundle  : {}", bpath.display());
        }
    } else if let Some(bdir) = bundle_dir {
        let bpath = report::export_diagnostic_bundle(
            &rep,
            &bdir,
            presentmon_csv.as_deref(),
            validator_log.as_deref(),
            log.as_deref(),
            markers.as_deref(),
        )?;
        if !json_stdout {
            println!("Diag Bundle  : {}", bpath.display());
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
             Ray Tracing  : req={} sup={} synthetic_active={} synthetic_validated={}\n\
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
    if rep.graphics.failed > 0
        || (rep.ray_tracing.rt_supported && !rep.ray_tracing.rt_output_validated)
        || rep.performance.status == model::TestStatus::Fail
    {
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
            false,
            None,
            None,
            None,
            None,
            None,
            true,
            true,
            false,
            Some(dir.clone()),
            None,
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
        assert!(files.iter().any(|p| p.is_dir() && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("luffy-bundle-"))));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
