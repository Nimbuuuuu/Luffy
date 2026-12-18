use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use luffy_gpu_check::d3d::GpuCtx;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;

use crate::model::{MatrixCell, MatrixReport, TestStatus};

pub const RESOLUTIONS: [&str; 6] = ["1280x720", "1600x900", "1920x1080", "2560x1440", "2560x1600", "3840x2160"];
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
                                detail: "Planned. Use --live-cell with this ID for gameplay.".into(),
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
        // Additional comparisons alongside the two reference console sweeps.
        let samples = [
            ("1280x720", "series-s", "hardware", "native", "off", "warm"),
            ("1920x1080", "series-s", "hardware", "native", "off", "warm"),
            ("1920x1080", "series-s", "off", "title_taau", "off", "warm"),
            ("1920x1080", "series-s", "hardware", "dlss_quality", "off", "warm"),
            ("1920x1080", "series-s", "hardware", "dlss_balanced", "off", "warm"),
            ("1920x1080", "series-s", "hardware", "dlss_performance", "off", "warm"),
            ("2560x1440", "series-x", "hardware", "dlss_quality", "off", "warm"),
            ("3840x2160", "series-x", "hardware", "native", "off", "warm"),
            ("3840x2160", "series-x", "off", "title_taau", "off", "warm"),
            ("3840x2160", "series-x", "hardware", "dlss_quality", "off", "warm"),
        ];
        CONSOLES.into_iter()
            .flat_map(|console| RESOLUTIONS.map(|res| (res, console, "hardware", "title_taau", "off", "warm")))
            .chain(samples)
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
                execute_bind_check(cell, exe, gdir);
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
                "Synthetic RTV allocation ({rw}x{rh} estimate for {} out) finished in {elapsed:.2} ms. No gameplay measurement.",
                cell.resolution
            );
        }
        Err(e) => {
            cell.status = TestStatus::Fail;
            cell.detail = format!("Standalone GPU allocation failed: {e:#}");
        }
    }
}

fn runtime_command(cell: &MatrixCell, exe: &Path, game_dir: &Path) -> Result<Command> {
    let data = PathBuf::from(&cell.isolated_data_dir);
    let cache = PathBuf::from(&cell.isolated_cache_dir);
    std::fs::create_dir_all(&data)?;
    std::fs::create_dir_all(&cache)?;
    let v_log = data.join("validator.jsonl");
    let game_exe = game_dir.join("game_scarlett_master.exe");
    ensure!(game_exe.is_file(), "Missing {}", game_exe.display());

    let (up, mode, scale_override) = match cell.reconstruction.as_str() {
        "native" => ("off", "default", Some("1/1")),
        "dlss_quality" => ("dlss", "quality", None),
        "dlss_balanced" => ("dlss", "balanced", None),
        "dlss_performance" => ("dlss", "performance", None),
        _ => ("off", "default", None),
    };

    let mut cmd = Command::new(exe);
    cmd.env_remove("LARP_TITLE_RENDER_SCALE").env_remove("LARP_UPSCALER_SCALE");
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
        .env("LARP_FRAME_GENERATION", &cell.frame_gen)
        .env("LARP_VALIDATOR_LOG", &v_log)
        .env("LARP_VALIDATOR_GPU_PASSES", "1");
    if mode != "default" {
        cmd.env("LARP_UPSCALER_SCALE", mode);
    }
    if let Some(sc) = scale_override {
        cmd.env("LARP_TITLE_RENDER_SCALE", sc);
    }
    Ok(cmd)
}

fn execute_bind_check(cell: &mut MatrixCell, exe: &Path, game_dir: &Path) {
    match runtime_command(cell, exe, game_dir).and_then(|mut cmd| Ok(cmd.status()?)) {
        Ok(st) if st.success() => {
            cell.status = TestStatus::Unverified;
            cell.detail = "Runtime bound successfully. Use --live-cell for gameplay.".into();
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

pub fn run_live_cell(id: &str, exe: &Path, game_dir: &Path, root: &Path, seconds: u64) -> Result<MatrixReport> {
    let root = std::path::absolute(root)?;
    let exe = std::path::absolute(exe)?;
    let game_dir = std::path::absolute(game_dir)?;
    let mut cell = build_full_matrix_plan(&root).into_iter().find(|c| c.id == id)
        .ok_or_else(|| anyhow::anyhow!("Unknown matrix cell. See matrix --full-plan --json."))?;
    ensure!(exe.is_file() && game_dir.join("game_scarlett_master.exe").is_file(), "Missing runtime or game executable");
    ensure!(cell.frame_gen == "off" || cell.reconstruction.starts_with("dlss_"), "Frame generation needs an external upscaler");
    let pair = root.join(id.rsplit_once('_').unwrap().0);
    let cache = pair.join("cache");
    let data = pair.join(&cell.cache_state);
    larp_core::ensure_outside_repo(&cache)?;
    larp_core::ensure_outside_repo(&data)?;
    std::fs::create_dir_all(&root)?;
    if cell.cache_state == "cold" {
        std::fs::create_dir(&pair)?;
    } else {
        ensure!(pair.join("cold/validator.jsonl").is_file() && cache.read_dir()?.next().is_some(),
            "First run the matching cold cell in the same session folder");
    }
    std::fs::create_dir(&data)?;
    cell.isolated_data_dir = data.display().to_string();
    cell.isolated_cache_dir = cache.display().to_string();
    let mut cmd = runtime_command(&cell, &exe, &game_dir)?;
    let log = std::fs::File::create(data.join("runtime.log"))?;
    let mut child = cmd.current_dir(exe.parent().unwrap()).arg("--execute")
        .stdout(Stdio::from(log.try_clone()?)).stderr(Stdio::from(log)).spawn()?;
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let outcome = loop {
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                cell.status = TestStatus::Fail;
            }
            break format!("runtime exited {status}");
        }
        if Instant::now() >= deadline {
            child.kill()?;
            child.wait()?;
            break format!("{seconds}s deadline reached");
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let path = data.join("validator.jsonl");
    cell.detail = match std::fs::File::open(path) {
        Ok(file) => summarize_live(&mut cell, std::io::BufReader::new(file))?,
        Err(e) => format!("No telemetry ({e})"),
    };
    cell.detail.push_str(&format!(". {outcome}"));
    Ok(MatrixReport { executed: true, total_cells: 1, cells: vec![cell] })
}

fn summarize_live(cell: &mut MatrixCell, reader: impl std::io::BufRead) -> Result<String> {
    use crate::json::Json;
    let mut samples = 0usize;
    let mut elapsed = 0.0;
    let mut observed = std::collections::BTreeSet::new();
    let dimensions = |v: &Json, key| {
        let pair = v.get(key)?.as_arr()?;
        Some(format!("{}x{}", pair.first()?.as_u64()?, pair.get(1)?.as_u64()?))
    };
    for line in reader.lines() {
        let Ok(v) = Json::parse(&line?) else { continue };
        if v.get("kind").and_then(Json::as_str) != Some("frame_sample")
            || !matches!(v.get("state").and_then(Json::as_str), Some("world_gameplay" | "driving")) {
            continue;
        }
        let Some(dt) = v.get("dt_ms").and_then(Json::as_f64).filter(|dt| dt.is_finite() && *dt > 0.0) else { continue };
        let output = dimensions(&v, "output_res");
        if let Some(actual) = &output && actual != "0x0" && actual != &cell.resolution {
            cell.status = TestStatus::Fail;
        }
        let render = dimensions(&v, "internal_res").filter(|_| v.get("internal_res_known").and_then(Json::as_bool) == Some(true));
        observed.insert(format!("{} -> {}", render.as_deref().unwrap_or("unknown"), output.as_deref().unwrap_or("unknown")));
        samples += 1;
        elapsed += dt;
    }
    if samples == 0 {
        return Ok("No gameplay frames observed".into());
    }
    let avg = elapsed / samples as f64;
    cell.frame_ms = Some(avg);
    cell.rendered_fps = Some(1000.0 / avg);
    Ok(format!("{samples} gameplay frames, internal -> output {observed:?}. Visual correctness unverified"))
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
        assert_eq!(plan.len(), 480);
        for cell in &plan {
            assert_eq!(larp_game::settings::output_choice(&cell.resolution), parse_dims(&cell.resolution));
            assert!(cell.isolated_data_dir.contains(&cell.id));
            assert!(cell.isolated_cache_dir.contains(&cell.id));
        }
    }

    #[test]
    fn live_measurement_excludes_loading_and_checks_actual_output() {
        let mut cell = build_full_matrix_plan(Path::new("isolated")).remove(0);
        let log = br#"{"kind":"frame_sample","state":"startup","dt_ms":800}
{"kind":"frame_sample","state":"driving","dt_ms":15,"output_res":[1280,720]}
{"kind":"frame_sample","state":"world_gameplay","dt_ms":25,"output_res":[1280,720],"internal_res_known":true,"internal_res":[848,480]}
{"partial": "#;
        let detail = summarize_live(&mut cell, &log[..]).unwrap();
        assert_eq!(cell.frame_ms, Some(20.0));
        assert_eq!(cell.rendered_fps, Some(50.0));
        assert!(detail.contains("unknown -> 1280x720") && detail.contains("848x480 -> 1280x720"));
        assert_eq!(cell.status, TestStatus::Unverified);
        cell.resolution = "1600x900".into();
        summarize_live(&mut cell, &log[..]).unwrap();
        assert_eq!(cell.status, TestStatus::Fail);
    }
}
