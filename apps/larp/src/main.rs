//! `larp`: the command-line front end.
//!
//! Every command reads the user's own files and writes only to stdout or to
//! the user's cache directory (outside the repository).

mod agility;
mod census;
mod copyback;
mod first_person_fov;
mod heap_events;
mod hooks;
mod inspect;
mod mips;
mod mods;
mod pieces;
mod run;
mod shader;
mod subrender;
mod translate;
mod weather;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};

/// The process's allocator: mimalloc v3 (3.3.2), whose per-thread heaps
/// keep the translation workers and the recording threads from queueing on
/// the system heap's locks. Only Rust's global allocator goes through
/// mimalloc; the title's CRT `malloc`, `XMemVirtualAlloc`, D3D12 and the
/// driver keep the system's heaps and `VirtualAlloc`.
#[cfg(not(feature = "diagnostics"))]
#[global_allocator]
static HEAP: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[cfg(feature = "diagnostics")]
#[global_allocator]
static HEAP: larp_gpu::Counting<mimalloc::MiMalloc> = larp_gpu::Counting(mimalloc::MiMalloc);

/// mimalloc commit tuning, from DarlingLucia `03ad2d8` (on the MiniXS
/// v2.1 base): purge freed pages after 200 ms instead of v3's 1000 ms and
/// commit page memory on demand, part of the lower commit charge of
/// DarlingLucia's v2.1.1 low-spec preset. Enum ids of `mi_option_e` in the mimalloc v3 the
/// `mimalloc` 0.1.52 / `libmimalloc-sys` 0.1.49 crates build (their default;
/// no `v2` feature here), checked against `c_src/mimalloc/v3/include/mimalloc.h`:
/// `mi_option_purge_delay` = 15, `mi_option_page_commit_on_demand` = 40.
/// Recheck both when bumping `libmimalloc-sys` (v2 has no
/// `page_commit_on_demand`; its option list ends at 38).
#[cfg(windows)]
const MI_OPTION_PURGE_DELAY: i32 = 15;
#[cfg(windows)]
const MI_OPTION_PAGE_COMMIT_ON_DEMAND: i32 = 40;

#[cfg(windows)]
unsafe extern "C" {
    // Exported by the mimalloc library the `mimalloc` crate links (without
    // its `extended` feature the binding is not re-exported).
    fn mi_option_set_default(option: i32, value: std::ffi::c_long);
}

/// Sets mimalloc's defaults (DarlingLucia / MiniXS tuning above). Defaults
/// only: a `MIMALLOC_PURGE_DELAY` / `MIMALLOC_PAGE_COMMIT_ON_DEMAND`
/// environment variable marks its option initialised and still wins.
#[cfg(windows)]
fn tune_allocator() {
    // SAFETY: writes mimalloc's option table for valid v3 option ids only.
    unsafe {
        mi_option_set_default(MI_OPTION_PURGE_DELAY, 200);
        mi_option_set_default(MI_OPTION_PAGE_COMMIT_ON_DEMAND, 1);
    }
}

/// The build's identity (`build.rs` `build_id`), kept in the executable as
/// `VODKA-BUILD-ID:<id>;` for the release script to check and logged at start.
#[used]
static BUILD_ID: &str = concat!("VODKA-BUILD-ID:", env!("VODKA_BUILD_ID"), ";");

#[derive(Parser)]
#[command(
    name = "luffy",
    version,
    about = "Luffy Core — Windows x64 + NVIDIA RTX Direct3D 12/DXR compatibility runtime"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Summarise one PE image: headers, sections, imports, TLS, build id.
    Inspect {
        file: PathBuf,
        /// List every imported function.
        #[arg(long)]
        imports: bool,
        /// List every exported function.
        #[arg(long)]
        exports: bool,
    },
    /// Aggregate the imports of every PE image under the given paths and
    /// show which ones our runtime covers. Defaults to the game directory
    /// (`LARP_GAME_DIR`).
    Census {
        paths: Vec<PathBuf>,
        /// Do not count host pass-through as covered.
        #[arg(long)]
        strict: bool,
        /// List every missing `dll!function`, most used first.
        #[arg(long)]
        missing: bool,
    },
    /// List the `dll!export` pairs an import library describes.
    LibExports {
        lib: PathBuf,
        /// List every export, not just per-DLL counts.
        #[arg(long)]
        list: bool,
    },
    /// Find shader containers in files or directories (also inside engine
    /// archives, if uncompressed) and report their layout.
    ShaderInfo {
        paths: Vec<PathBuf>,
        /// Print one line per container found.
        #[arg(long)]
        verbose: bool,
        /// Also list the decoded native instructions (implies --verbose).
        #[arg(long)]
        disasm: bool,
    },
    /// Run every shader found (containers, SGD5 files) through the
    /// translator and report what it cannot handle yet.
    Translate {
        paths: Vec<PathBuf>,
        /// Check emitted DXIL with dxil.dll's validator (`LARP_DXIL`,
        /// else the newest Windows SDK's).
        #[arg(long)]
        validate: bool,
        /// Also create a host D3D12 pipeline for each emitted shader.
        #[arg(long)]
        pipelines: bool,
        /// Print one line per program and outcome.
        #[arg(long)]
        list: bool,
        /// Worker threads (default: every logical core; with --pipelines
        /// 3/4 of them, 2 to 24, fewer on low commit headroom).
        #[arg(long)]
        jobs: Option<usize>,
    },
    /// Pre-warm the gameplay disk shader cache (`LARP_CACHE_DIR/shaders`)
    /// using the exact same host device limits and cache key as `larp run`.
    PrepareShaders {
        paths: Vec<PathBuf>,
        /// Also warm host D3D12 pipelines for each translated shader (alias for full).
        #[arg(long, conflicts_with = "prepare_mode")]
        pipelines: bool,
        /// Choose offline preparation. Without either flag, only translate shaders.
        #[arg(long, value_enum)]
        prepare_mode: Option<translate::PrepareMode>,
        /// Worker threads. Pipeline checks default to 3/4 of logical CPUs,
        /// capped at 24 (8 on AMD). Low memory can reduce concurrency.
        #[arg(long)]
        jobs: Option<usize>,
    },
    /// Prepare, map and bind a title executable; with --execute, run it.
    Run {
        exe: PathBuf,
        /// What unimplemented imports do when called.
        #[arg(long, value_enum, default_value_t = Unimplemented::Trap)]
        unimplemented: Unimplemented,
        /// Disable host pass-through (everything must be implemented by us).
        #[arg(long)]
        strict: bool,
        /// Actually start the title. Without it, stop after binding.
        #[arg(long)]
        execute: bool,
        /// The console model the title sees (device type, memory).
        #[arg(long, value_enum, default_value_t = Console::SeriesX)]
        console: Console,
        /// Target in MB for lowering texture and geometry category budgets,
        /// relative to the console's streaming pool. The native total pool
        /// stays available for required loads. The title drops levels to fit
        /// the category targets.
        #[arg(long, value_name = "MB")]
        stream_budget: Option<u64>,
        /// The budget of the card's memory the layer goes by, in MB, in
        /// place of the system's where it is lower: for a card other
        /// programs share, or to run as a smaller card.
        #[arg(long, value_name = "MB")]
        card_budget: Option<u64>,
        /// Arguments for the title, after `--` (it reads the whole command
        /// line; a title that relaunches itself passes some).
        #[arg(last = true)]
        title_args: Vec<String>,
    },
    /// Show the paths the environment gives (`LARP_GAME_DIR`,
    /// `LARP_CACHE_DIR`, `LARP_DATA_DIR`) and check them.
    Config,
    /// Put NVIDIA's shader heap setting into this program's driver profile
    /// (`larp-gpu` `nvprofile.rs`). Exit code 0 set, 1 failed, 2 needs
    /// administrator rights, 3 nothing to do here.
    // VILauncher reports the hyphenated spelling (#668).
    #[command(visible_alias = "nv-profile")]
    Nvprofile,
}

#[derive(Clone, Copy, ValueEnum)]
enum Unimplemented {
    Trap,
    Zero,
}

#[derive(Clone, Copy, ValueEnum)]
enum Console {
    SeriesX,
    SeriesS,
}

fn main() -> Result<()> {
    #[cfg(windows)]
    tune_allocator();
    larp_core::logging::init();
    // The baseline launcher inspects this marker before starting a v3 binary
    // on older CPUs. Leave custom builds targeting a lower baseline alone.
    #[cfg(all(
        target_arch = "x86_64",
        target_feature = "avx2",
        target_feature = "bmi1",
        target_feature = "bmi2",
        target_feature = "f16c",
        target_feature = "fma",
        target_feature = "lzcnt",
        target_feature = "movbe",
        target_feature = "popcnt",
        target_feature = "sse4.2",
        target_feature = "cmpxchg16b",
    ))]
    std::hint::black_box("VODKA-CPU:x86-64-v3;");
    // Logs the whole marker so link-time optimisation cannot drop its text.
    tracing::info!(build = std::hint::black_box(BUILD_ID), "vodka build");
    larp_tracy::thread_name("larp-main");
    larp_tracy::wait_for_profiler();
    let cli = Cli::parse();
    match cli.command {
        Command::Inspect {
            file,
            imports,
            exports,
        } => inspect::run(&file, imports, exports),
        Command::Census {
            paths,
            strict,
            missing,
        } => census::run(paths, strict, missing),
        Command::LibExports { lib, list } => inspect::lib_exports(&lib, list),
        Command::ShaderInfo {
            paths,
            verbose,
            disasm,
        } => shader::run(paths, verbose || disasm, disasm),
        Command::Translate {
            paths,
            validate,
            pipelines,
            list,
            jobs,
        } => {
            // `LARP_VIEW_LIMIT=<null slot>`: translate as on a host whose view heap is capped
            // there, with the end of the title's slots that follows from it.
            if let Some(n) = std::env::var("LARP_VIEW_LIMIT").ok().and_then(|v| v.parse().ok()) {
                larp_hle::translate_as_host(n);
            }
            if pipelines {
                larp_loader::report_unhandled_crashes();
            }
            translate::run(paths, validate, pipelines, list, jobs)
        }
        Command::PrepareShaders {
            paths,
            pipelines,
            prepare_mode,
            jobs,
        } => {
            use translate::PrepareMode;
            // Include the faulting module in the launcher's current-run diagnostics.
            larp_loader::report_unhandled_crashes();
            let mode = prepare_mode.unwrap_or(if pipelines { PrepareMode::Full } else { PrepareMode::Fast });
            translate::prepare_shaders(paths, mode, jobs)
        }
        Command::Run {
            exe,
            unimplemented,
            strict,
            execute,
            console,
            stream_budget,
            card_budget,
            title_args,
        } => {
            // Mods load before the title is mapped and started, as LarpCity's do.
            if execute {
                mods::start_ultrawide(exe.parent());
                mods::load_mods();
            }
            run::run(&exe, unimplemented, strict, execute, console, stream_budget, card_budget, &title_args)
        }
        Command::Config => show_config(),
        Command::Nvprofile => std::process::exit(larp_hle::nvprofile::command()),
    }
}

fn show_config() -> Result<()> {
    let cfg = larp_core::Config::load()?;
    let game = match &cfg.game_dir {
        Some(p) if p.exists() => format!("{}", p.display()),
        Some(p) => format!("{}  (does not exist)", p.display()),
        None => "(not set)".to_owned(),
    };
    let (gpu_name, vendor_id, vram_mb, driver_ver, dxr_tier) = probe_nvidia_gpu();
    let settings_path = cfg.data_dir.join("settings.ini");
    let ini = std::fs::read_to_string(&settings_path).unwrap_or_default();
    let ini_val = |key: &str, default: &str| -> String {
        ini.lines()
            .filter_map(|l| l.split([';', '#']).next())
            .filter_map(|l| l.split_once('='))
            .rfind(|(k, _)| k.trim().eq_ignore_ascii_case(key))
            .map(|(_, v)| v.trim().to_owned())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| default.to_owned())
    };
    let env_or_ini = |env_k: &str, ini_k: &str, default: &str| -> String {
        std::env::var(env_k)
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| ini_val(ini_k, default))
    };
    let console = std::env::var("LARP_CONSOLE").unwrap_or_else(|_| "series-x (run default)".to_owned());
    let upscaler = env_or_ini("LARP_UPSCALER", "upscaler", "default");
    let frame_gen = env_or_ini("LARP_FRAME_GENERATION", "frame_generation", "off");
    let ray_tracing = std::env::var("LARP_RT").unwrap_or_else(|_| "hardware".to_owned());
    let tex_detail = env_or_ini("LARP_TEXTURE_DETAIL", "texture_detail", "full");
    let fps_cap = env_or_ini("LARP_FRAME_RATE", "frame_rate", "default");
    let out_res = std::env::var("LARP_RESOLUTION").unwrap_or_else(|_| "selected at startup".to_owned());
    let internal_res = if upscaler.eq_ignore_ascii_case("off") || upscaler == "0" {
        format!("Title scale requested ({})", env_or_ini("LARP_TITLE_RENDER_SCALE", "scaling_mode", "default"))
    } else {
        format!("Upscaler scale requested ({})", env_or_ini("LARP_UPSCALER_SCALE", "upscaler_mode", "default"))
    };
    let d3d12_ok = PathBuf::from(r"C:\Windows\System32\d3d12.dll").exists();
    let dxc_ok = std::env::var_os("DXC").is_some()
        || PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\dxc.exe").exists();
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from));
    let agility_ok = exe_dir
        .as_deref()
        .is_some_and(|d| d.join("D3D12").join("D3D12Core.dll").is_file());
    let shader_replace_ok = exe_dir
        .as_deref()
        .is_some_and(|d| d.join("shader-replace").is_dir())
        || PathBuf::from("target/shader-replace").is_dir();

    let backend = std::env::var("LARP_RENDER_BACKEND")
        .ok()
        .and_then(|v| larp_vk::RenderBackend::parse(&v))
        .unwrap_or_default();
    let arch = larp_vk::NvidiaArchitecture::detect(&gpu_name);
    let vk_caps = larp_vk::probe_vulkan_nvidia();

    println!("gpu             : {gpu_name} (vendor=0x{vendor_id:04x}, arch={}, driver={driver_ver}, dedicated={vram_mb} MiB)", arch.label());
    println!("dxr_tier        : {dxr_tier}");
    println!("render_backend  : {} (dx12=production, vulkan=experimental)", backend.as_str());
    println!(
        "vulkan_probe    : loader={}, device={}, api={}, shader_object={}, ray_query={}, rt_pipeline={}",
        vk_caps.loader_present,
        vk_caps.device_found,
        if vk_caps.api_version.is_empty() { "n/a" } else { vk_caps.api_version.as_str() },
        vk_caps.ext_shader_object,
        vk_caps.ext_ray_query,
        vk_caps.ext_ray_tracing_pipeline
    );
    println!("profile         : {console}");
    println!("internal_res    : {internal_res}");
    println!("output_res      : {out_res}");
    println!("ray_tracing     : {ray_tracing}");
    println!("texture_quality : {tex_detail}");
    println!("frame_rate_cap  : {fps_cap}");
    println!("reconstruction  : upscaler={upscaler}, frame_gen={frame_gen}");
    println!("cache_dir       : {}", cfg.cache_dir.display());
    println!("data_dir        : {}", cfg.data_dir.display());
    println!("game_dir        : {game}");
    println!("settings_ini    : {}", settings_path.display());
    println!("dependencies    : d3d12.dll={d3d12_ok}, agility_sdk_620={agility_ok}, dxc.exe={dxc_ok}, shader-replace={shader_replace_ok}");
    for p in cfg.game_dir.iter().chain([&cfg.cache_dir, &cfg.data_dir]) {
        if let Err(e) = larp_core::ensure_outside_repo(p) {
            println!("POLICY VIOLATION: {e}");
        }
    }
    Ok(())
}

#[cfg(windows)]
fn probe_nvidia_gpu() -> (String, u32, u64, String, &'static str) {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIAdapter1, IDXGIFactory1,
    };

    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            return ("Unknown (DXGI init failed)".to_owned(), 0, 0, "unknown".to_owned(), "Unknown");
        };
        let mut fallback = None;
        let mut i = 0;
        while let Ok(adapter) = factory.EnumAdapters1(i) {
            i += 1;
            let Ok(desc) = adapter.GetDesc1() else { continue };
            if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                continue;
            }
            let name = String::from_utf16_lossy(
                &desc.Description[..desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len())],
            );
            let vram_mb = (desc.DedicatedVideoMemory as u64) >> 20;
            let driver_ver = if let Ok(umd) = adapter.CheckInterfaceSupport(&windows::core::GUID::from_u128(0x9b7e4c0f_342c_4106_a19f_4f2704f689f0)) {
                format!("{}.{}.{}.{}", (umd >> 48) & 0xffff, (umd >> 32) & 0xffff, (umd >> 16) & 0xffff, umd & 0xffff)
            } else {
                "unknown".to_owned()
            };
            let tier = check_dxr_tier(&adapter);
            let entry = (name, desc.VendorId, vram_mb, driver_ver, tier);
            if desc.VendorId == 0x10DE {
                return entry;
            }
            if fallback.is_none() {
                fallback = Some(entry);
            }
        }
        return fallback.unwrap_or_else(|| ("No hardware adapter".to_owned(), 0, 0, "unknown".to_owned(), "None"));
    }

    unsafe fn check_dxr_tier(adapter: &IDXGIAdapter1) -> &'static str {
        use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
        use windows::Win32::Graphics::Direct3D12::{
            D3D12CreateDevice, D3D12_FEATURE_D3D12_OPTIONS5, D3D12_FEATURE_DATA_D3D12_OPTIONS5,
            D3D12_RAYTRACING_TIER_1_0, D3D12_RAYTRACING_TIER_1_1, ID3D12Device,
        };

        let mut dev: Option<ID3D12Device> = None;
        if let Err(e) = unsafe { D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_12_0, &mut dev) } {
            let _ = e;
            return "Unavailable (missing D3D12Core.dll v620)";
        }
        let Some(dev) = dev else { return "Unavailable" };
        let mut opts5 = D3D12_FEATURE_DATA_D3D12_OPTIONS5::default();
        if unsafe {
            dev.CheckFeatureSupport(
                D3D12_FEATURE_D3D12_OPTIONS5,
                std::ptr::from_mut(&mut opts5).cast(),
                size_of::<D3D12_FEATURE_DATA_D3D12_OPTIONS5>() as u32,
            )
        }
        .is_err()
        {
            return "Unknown";
        }
        match opts5.RaytracingTier.0 {
            t if t > D3D12_RAYTRACING_TIER_1_1.0 => "Tier 1.2 (SER/OMM + RayQuery + DXR)",
            t if t == D3D12_RAYTRACING_TIER_1_1.0 => "Tier 1.1 (RayQuery + DXR)",
            t if t == D3D12_RAYTRACING_TIER_1_0.0 => "Tier 1.0 (DXR)",
            _ => "Not supported",
        }
    }
}

#[cfg(not(windows))]
fn probe_nvidia_gpu() -> (String, u32, u64, String, &'static str) {
    ("Unsupported OS".to_owned(), 0, 0, "unknown".to_owned(), "None")
}

/// Paths given on the command line, or the game directory (`LARP_GAME_DIR`).
pub(crate) fn default_paths(paths: Vec<PathBuf>) -> Result<Vec<PathBuf>> {
    if !paths.is_empty() {
        return Ok(paths);
    }
    let game = larp_core::Config::load()?.game_dir;
    anyhow::ensure!(game.is_some(), "no paths given and LARP_GAME_DIR is not set");
    Ok(game.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::error::ErrorKind;

    #[test]
    fn nvprofile_answers_to_nv_profile_too() {
        for name in ["nvprofile", "nv-profile"] {
            let cli = Cli::try_parse_from(["vodka", name]).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(matches!(cli.command, Command::Nvprofile), "{name}");
            let help = Cli::try_parse_from(["vodka", name, "--help"]).err().expect("subcommand help");
            assert_eq!(help.kind(), ErrorKind::DisplayHelp, "{name}");
        }
        assert!(Cli::try_parse_from(["vodka", "nv_profile"]).is_err());
    }

    #[test]
    fn nvprofile_alias_is_visible_in_help() {
        let help = Cli::try_parse_from(["vodka", "--help"]).err().expect("top-level help");
        assert_eq!(help.kind(), ErrorKind::DisplayHelp);
        let text = help.to_string();
        assert!(text.split_whitespace().any(|word| word == "nvprofile"), "{text}");
        assert!(text.contains("nv-profile"), "{text}");
    }
}
