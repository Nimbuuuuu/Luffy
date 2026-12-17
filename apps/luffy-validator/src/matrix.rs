use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use anyhow::Result;
use luffy_gpu_check::d3d::GpuCtx;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;

use crate::model::{MatrixCell, MatrixReport, TestStatus};

pub const RESOLUTIONS: [&str; 4] = ["1280x720", "1920x1080", "2560x1440", "3840x2160"];
pub const CONSOLES: [&str; 2] = ["series-s", "series-x"];
pub const RT_STATES: [&str; 2] = ["hardware", "off"];
pub const RECONSTRUCTIONS: [(&str, &str, &str); 5] = [
    ("native", "off", "native"),
    ("title_taau", "off", "default"),
    ("dlss_quality", "dlss", "quality"),
    ("dlss_balanced", "dlss", "balanced"),
    ("dlss_performance", "dlss", "performance"),
];
pub const FRAME_GENS: [(&str, &str); 2] = [("off", "off"), ("2x", "2x")];
pub const CACHE_STATES: [&str; 2] = ["cold", "warm"];

pub fn build_full_matrix_plan(iso_root: &Path) -> Vec<MatrixCell> {
    let mut cells = Vec::new();
    for res in RESOLUTIONS {
        for console in CONSOLES {
            for rt in RT_STATES {
                for (rec_name, _up, _mode) in RECONSTRUCTIONS {
                    for (fg_name, _fg) in FRAME_GENS {
                        for cache in CACHE_STATES {
                            let id = format!("{console}_{res}_rt-{rt}_{rec_name}_fg-{fg_name}_{cache}");
                            let data_dir = iso_root.join(&id).join("data");
                            let cache_dir = iso_root.join(&id).join(if cache == "warm" { "cache-warm" } else { "cache-cold" });
                            cells.push(MatrixCell {
                                id,
                                resolution: res.into(),
                                console_profile: console.into(),
                                rt: rt.into(),
                                reconstruction: rec_name.into(),
                                frame_gen: fg_name.into(),
                                cache_state: cache.into(),
                                status: TestStatus::Unverified,
                                isolated_data_dir: data_dir.display().to_string(),
                                isolated_cache_dir: cache_dir.display().to_string(),
                                rendered_fps: None,
                                frame_ms: None,
                                vram_used_mb: None,
                                detail: "Planned (isolated env; run with --execute for benchmark execution)".into(),
                            });
                        }
                    }
                }
            }
        }
    }
    cells
}

/// Curated subset for interactive matrix execution without taking hours, plus
/// full plan enumeration (`build_full_matrix_plan`).
pub fn run_matrix(
    ctx: &GpuCtx,
    execute: bool,
    full_plan: bool,
    runtime_exe: Option<&Path>,
    game_dir: Option<&Path>,
) -> MatrixReport {
    let iso_root = std::env::temp_dir().join(format!("luffy-validator-matrix-{}", std::process::id()));
    let mut cells = if full_plan {
        build_full_matrix_plan(&iso_root)
    } else {
        // Controlled baseline matrix: FG=off on all baseline comparisons across 720p/1080p/1440p/4K,
        // RT on vs off (accuracy preserves RT=hardware), and Native vs Original TAAU vs DLSS modes.
        let samples = [
            ("1280x720", "series-s", "hardware", "title_taau", "off", "warm"),
            ("1280x720", "series-s", "hardware", "native", "off", "warm"),
            ("1920x1080", "series-s", "hardware", "title_taau", "off", "warm"),
            ("1920x1080", "series-s", "hardware", "native", "off", "warm"),
            ("1920x1080", "series-s", "off", "title_taau", "off", "warm"),
            ("1920x1080", "series-s", "hardware", "dlss_quality", "off", "warm"),
            ("1920x1080", "series-s", "hardware", "dlss_balanced", "off", "warm"),
            ("1920x1080", "series-s", "hardware", "dlss_performance", "off", "warm"),
            ("2560x1440", "series-s", "hardware", "title_taau", "off", "warm"),
            ("2560x1440", "series-x", "hardware", "dlss_quality", "off", "warm"),
            ("3840x2160", "series-x", "hardware", "title_taau", "off", "warm"),
            ("3840x2160", "series-x", "hardware", "native", "off", "warm"),
            ("3840x2160", "series-x", "off", "title_taau", "off", "warm"),
            ("3840x2160", "series-x", "hardware", "dlss_quality", "off", "warm"),
        ];
        samples
            .into_iter()
            .map(|(res, console, rt, rec, fg, cache)| {
                let id = format!("{console}_{res}_rt-{rt}_{rec}_fg-{fg}_{cache}");
                MatrixCell {
                    id: id.clone(),
                    resolution: res.into(),
                    console_profile: console.into(),
                    rt: rt.into(),
                    reconstruction: rec.into(),
                    frame_gen: fg.into(),
                    cache_state: cache.into(),
                    status: TestStatus::Unverified,
                    isolated_data_dir: iso_root.join(&id).join("data").display().to_string(),
                    isolated_cache_dir: iso_root.join(&id).join("cache").display().to_string(),
                    rendered_fps: None,
                    frame_ms: None,
                    vram_used_mb: None,
                    detail: "Isolated cell ready".into(),
                }
            })
            .collect()
    };

    if execute {
        for cell in &mut cells {
            if let (Some(exe), Some(gdir)) = (runtime_exe, game_dir)
                && exe.is_file()
                && gdir.is_dir()
            {
                execute_live_cell(cell, exe, gdir);
            } else {
                execute_standalone_cell(ctx, cell);
            }
        }
        let _ = std::fs::remove_dir_all(&iso_root);
    }

    MatrixReport {
        executed: execute,
        total_cells: cells.len(),
        cells,
    }
}

fn execute_standalone_cell(ctx: &GpuCtx, cell: &mut MatrixCell) {
    let Some((w, h)) = parse_dims(&cell.resolution) else {
        cell.status = TestStatus::Fail;
        cell.detail = "Invalid resolution".into();
        return;
    };
    let scale = match cell.reconstruction.as_str() {
        "dlss_quality" | "title_taau" => 0.67,
        "dlss_balanced" => 0.58,
        "dlss_performance" => 0.50,
        _ => 1.0,
    };
    let rw = ((w as f64 * scale).round() as u32).max(64);
    let rh = ((h as f64 * scale).round() as u32).max(64);

    let t0 = Instant::now();
    let res = (|| -> Result<()> {
        let rt = ctx.create_texture_2d(
            rw,
            rh,
            1,
            1,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
            None,
        )?;
        let heap = ctx.create_descriptor_heap(D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 1, false)?;
        let rtv = unsafe { heap.GetCPUDescriptorHandleForHeapStart() };
        unsafe { ctx.device.CreateRenderTargetView(&rt, None, rtv) };
        ctx.begin()?;
        unsafe { ctx.list.ClearRenderTargetView(rtv, &[0.1, 0.2, 0.3, 1.0], None) };
        ctx.submit_and_wait()?;
        Ok(())
    })();

    let elapsed = t0.elapsed().as_secs_f64() * 1000.0;
    let mem = ctx.memory_snapshot().ok();
    match res {
        Ok(()) => {
            cell.status = TestStatus::Pass;
            // Never report synthetic RTV clear duration as gameplay FPS!
            cell.frame_ms = None;
            cell.rendered_fps = None;
            cell.vram_used_mb = mem.map(|m| m.vram_used_mb);
            cell.detail = format!(
                "Isolated RTV sanity ({rw}x{rh} internal for {} out) finished in {elapsed:.2} ms; gameplay FPS requires live capture",
                cell.resolution
            );
        }
        Err(e) => {
            cell.status = TestStatus::Fail;
            cell.detail = format!("Standalone GPU allocation failed: {e:#}");
        }
    }
}

fn execute_live_cell(cell: &mut MatrixCell, exe: &Path, game_dir: &Path) {
    let data = PathBuf::from(&cell.isolated_data_dir);
    let cache = PathBuf::from(&cell.isolated_cache_dir);
    let _ = std::fs::create_dir_all(&data);
    let _ = std::fs::create_dir_all(&cache);
    let v_log = data.join("validator.jsonl");
    let game_exe = game_dir.join("game_scarlett_master.exe");
    if !game_exe.is_file() {
        cell.status = TestStatus::Unverified;
        cell.detail = format!("Missing {} for live cell launch", game_exe.display());
        return;
    }

    let (up, mode, scale_override) = match cell.reconstruction.as_str() {
        "native" => ("off", "default", Some("1/1")),
        "dlss_quality" => ("dlss", "quality", None),
        "dlss_balanced" => ("dlss", "balanced", None),
        "dlss_performance" => ("dlss", "performance", None),
        _ => ("off", "default", None),
    };

    let t0 = Instant::now();
    let mut cmd = Command::new(exe);
    cmd.arg("run")
        .arg(&game_exe)
        .arg("--console")
        .arg(&cell.console_profile)
        .env("LARP_GAME_DIR", game_dir)
        .env("LARP_DATA_DIR", &data)
        .env("LARP_CACHE_DIR", &cache)
        .env("LARP_RESOLUTION", &cell.resolution)
        .env("LARP_RT", &cell.rt)
        .env("LARP_UPSCALER", up)
        .env("LARP_UPSCALER_SCALE", mode)
        .env("LARP_FRAME_GENERATION", &cell.frame_gen)
        .env("LARP_VALIDATOR_LOG", &v_log)
        .env("LARP_VALIDATOR_GPU_PASSES", "1");
    if let Some(sc) = scale_override {
        cmd.env("LARP_TITLE_RENDER_SCALE", sc);
    }
    let status = cmd.status();

    match status {
        Ok(st) if st.success() => {
            cell.status = TestStatus::Pass;
            cell.frame_ms = Some(t0.elapsed().as_secs_f64() * 1000.0);
            cell.detail = "Isolated runtime bind check succeeded".into();
        }
        Ok(st) => {
            cell.status = TestStatus::Fail;
            cell.detail = format!("Runtime exited with code {:?}", st.code());
        }
        Err(e) => {
            cell.status = TestStatus::Fail;
            cell.detail = format!("Failed to spawn runtime: {e}");
        }
    }
}

fn parse_dims(s: &str) -> Option<(u32, u32)> {
    let (a, b) = s.split_once('x')?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrix_enumerates_exact_combinations_and_isolates_directories() {
        let root = Path::new("C:/temp/iso");
        let plan = build_full_matrix_plan(root);
        // 4 res * 2 consoles * 2 RT * 5 recon * 2 FG * 2 cache = 320 isolated combinations
        assert_eq!(plan.len(), 320);
        for cell in &plan {
            assert!(cell.isolated_data_dir.contains(&cell.id));
            assert!(cell.isolated_cache_dir.contains(&cell.id));
        }
    }
}
