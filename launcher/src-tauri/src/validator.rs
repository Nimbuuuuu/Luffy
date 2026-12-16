use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

#[derive(Default, Clone)]
pub struct ValidatorRunner {
    child: Arc<Mutex<Option<Child>>>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidatorStatus {
    pub active: bool,
    pub message: String,
    pub report_json: Option<String>,
    pub report_path: Option<String>,
    pub failed: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidatorRunRequest {
    pub mode: String,
    pub debug_layer: bool,
    pub bench_pipelines: bool,
    pub include_matrix: bool,
    pub cache_dir: Option<String>,
    pub game_dir: Option<String>,
    pub runtime_exe: Option<String>,
    pub log_path: Option<String>,
    pub validator_log_path: Option<String>,
    pub presentmon_csv: Option<String>,
    pub reference_profile: Option<String>,
    pub ref_image: Option<String>,
    pub capture_image: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportEntry {
    pub name: String,
    pub path: String,
    pub kind: String,
    pub size_bytes: u64,
    pub modified_epoch: u64,
}

pub fn reports_dir(base: &Path) -> PathBuf {
    base.join("validator-reports")
}

pub fn find_validator_exe(base: &Path, larp_exe: &Path) -> Result<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(cur) = std::env::current_exe()
        && let Some(dir) = cur.parent()
    {
        candidates.push(dir.join("luffy-validator.exe"));
    }
    candidates.push(base.join("luffy-validator.exe"));
    if let Some(dir) = larp_exe.parent() {
        candidates.push(dir.join("luffy-validator.exe"));
    }
    for rel in [
        "target/release/luffy-validator.exe",
        "target/debug/luffy-validator.exe",
        "../target/release/luffy-validator.exe",
        "../target/debug/luffy-validator.exe",
        "../../target/release/luffy-validator.exe",
        "../../target/debug/luffy-validator.exe",
        "dist/Luffy-win64/luffy-validator.exe",
    ] {
        candidates.push(PathBuf::from(rel));
    }
    candidates
        .into_iter()
        .find(|p| p.is_file())
        .context("Could not find luffy-validator.exe beside Luffy.Launcher.exe or in target/")
}

pub fn load_profiles(
    base: &Path,
    larp_exe: &Path,
    reference_profile: Option<&str>,
) -> Result<serde_json::Value> {
    let exe = find_validator_exe(base, larp_exe)?;
    let mut cmd = crate::process::command(exe);
    cmd.arg("profiles").arg("--json");
    if let Some(p) = reference_profile.filter(|s| !s.trim().is_empty()) {
        cmd.arg("--reference-profile").arg(p);
    }
    let out = cmd.output().context("Running luffy-validator profiles")?;
    ensure!(
        out.status.success(),
        "luffy-validator profiles failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(serde_json::from_slice(&out.stdout)?)
}

pub fn start_validation(
    app: AppHandle,
    runner: ValidatorRunner,
    base: PathBuf,
    larp_exe: PathBuf,
    req: ValidatorRunRequest,
) -> Result<()> {
    let exe = find_validator_exe(&base, &larp_exe)?;
    let out_dir = reports_dir(&base);
    fs::create_dir_all(&out_dir)?;

    {
        let guard = runner.child.lock().unwrap();
        ensure!(guard.is_none(), "Validator run is already active");
    }

    let mut cmd = crate::process::command(&exe);
    cmd.arg("run")
        .arg("--mode")
        .arg(match req.mode.as_str() {
            "live" => "live",
            "reference" => "reference",
            _ => "standalone",
        })
        .arg("--out-dir")
        .arg(&out_dir)
        .arg("--json")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    if req.debug_layer {
        cmd.arg("--debug-layer");
    }
    if req.bench_pipelines {
        cmd.arg("--bench-pipelines");
    }
    if req.include_matrix {
        cmd.arg("--matrix");
    }
    for (flag, val) in [
        ("--cache-dir", &req.cache_dir),
        ("--game-dir", &req.game_dir),
        ("--runtime-exe", &req.runtime_exe),
        ("--log", &req.log_path),
        ("--validator-log", &req.validator_log_path),
        ("--presentmon-csv", &req.presentmon_csv),
        ("--reference-profile", &req.reference_profile),
        ("--ref-image", &req.ref_image),
        ("--capture-image", &req.capture_image),
    ] {
        if let Some(v) = val.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
            cmd.arg(flag).arg(v);
        }
    }

    let child = cmd.spawn().context("Spawning luffy-validator.exe")?;
    {
        *runner.child.lock().unwrap() = Some(child);
    }

    let _ = app.emit(
        "validator-status",
        ValidatorStatus {
            active: true,
            message: "Running Luffy Validator…".into(),
            report_json: None,
            report_path: None,
            failed: false,
        },
    );

    std::thread::spawn(move || {
        let output = {
            // Take stdout/stderr wait cleanly by polling/waiting outside long locks?
            // Take child briefly only to wait_with_output? Notice stop() kills child via separate handle if held.
            // Better: hold child in mutex only for wait? No, wait consumes Child! If we wait inside mutex, stop() would deadlock!
            // Instead wait with try_wait loop cleanly so stop() can kill immediately!
            loop {
                let done = {
                    let mut guard = runner.child.lock().unwrap();
                    match guard.as_mut() {
                        Some(ch) => match ch.try_wait() {
                            Ok(Some(_status)) => guard.take(),
                            Ok(None) => None,
                            Err(_) => guard.take(),
                        },
                        None => break None,
                    }
                };
                if let Some(ch) = done {
                    break ch.wait_with_output().ok();
                }
                std::thread::sleep(std::time::Duration::from_millis(80));
            }
        };

        let status_msg = match output {
            Some(out) => {
                let txt = String::from_utf8_lossy(&out.stdout).into_owned();
                let err = String::from_utf8_lossy(&out.stderr).into_owned();
                let parsed_ok = out.status.success() && serde_json::from_str::<serde_json::Value>(&txt).is_ok();
                let newest = list_reports(&base)
                    .into_iter()
                    .find(|r| r.kind == "json")
                    .map(|r| r.path);
                if parsed_ok {
                    ValidatorStatus {
                        active: false,
                        message: "Validator run completed cleanly.".into(),
                        report_json: Some(txt),
                        report_path: newest,
                        failed: false,
                    }
                } else if serde_json::from_str::<serde_json::Value>(&txt).is_ok() {
                    ValidatorStatus {
                        active: false,
                        message: if err.trim().is_empty() {
                            "Validator completed with failed assertions.".into()
                        } else {
                            err.trim().to_owned()
                        },
                        report_json: Some(txt),
                        report_path: newest,
                        failed: true,
                    }
                } else {
                    ValidatorStatus {
                        active: false,
                        message: if err.trim().is_empty() {
                            "Validator exited unexpectedly.".into()
                        } else {
                            err.trim().to_owned()
                        },
                        report_json: None,
                        report_path: None,
                        failed: true,
                    }
                }
            }
            None => ValidatorStatus {
                active: false,
                message: "Validator run stopped.".into(),
                report_json: None,
                report_path: None,
                failed: false,
            },
        };
        let _ = app.emit("validator-status", status_msg);
    });

    Ok(())
}

pub fn stop_validation(runner: &ValidatorRunner) -> Result<()> {
    let mut guard = runner.child.lock().unwrap();
    if let Some(mut ch) = guard.take() {
        let _ = ch.kill();
        let _ = ch.wait();
    }
    Ok(())
}

pub fn compare_images(
    base: &Path,
    larp_exe: &Path,
    reference: &str,
    capture: &str,
    ref_meta: Option<&str>,
    cap_meta: Option<&str>,
) -> Result<serde_json::Value> {
    let exe = find_validator_exe(base, larp_exe)?;
    let out_dir = reports_dir(base);
    fs::create_dir_all(&out_dir)?;
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let heatmap = out_dir.join(format!("heatmap-{ts}.png"));

    let mut cmd = crate::process::command(exe);
    cmd.arg("compare-images")
        .arg(reference)
        .arg(capture)
        .arg("--heatmap-out")
        .arg(&heatmap)
        .arg("--json");
    if let Some(m) = ref_meta.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.arg("--ref-meta").arg(m);
    }
    if let Some(m) = cap_meta.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.arg("--cap-meta").arg(m);
    }
    let out = cmd.output().context("Running compare-images")?;
    ensure!(
        out.status.success(),
        "compare-images failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(serde_json::from_slice(&out.stdout)?)
}

pub fn compare_builds(
    base: &Path,
    larp_exe: &Path,
    baseline: &str,
    candidate: &str,
) -> Result<serde_json::Value> {
    let exe = find_validator_exe(base, larp_exe)?;
    let out_dir = reports_dir(base);
    fs::create_dir_all(&out_dir)?;
    let out = crate::process::command(exe)
        .arg("compare-builds")
        .arg(baseline)
        .arg(candidate)
        .arg("--out-dir")
        .arg(&out_dir)
        .arg("--json")
        .output()
        .context("Running compare-builds")?;
    ensure!(
        out.status.success(),
        "compare-builds failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(serde_json::from_slice(&out.stdout)?)
}

pub fn list_reports(base: &Path) -> Vec<ReportEntry> {
    let dir = reports_dir(base);
    let mut list = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else { return list };
    for e in entries.flatten() {
        let p = e.path();
        if !p.is_file() {
            continue;
        }
        let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
        if !matches!(ext.as_str(), "json" | "csv" | "html") {
            continue;
        }
        let meta = e.metadata().ok();
        let mod_ts = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        list.push(ReportEntry {
            name: p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_owned(),
            path: p.display().to_string(),
            kind: ext,
            size_bytes: meta.map_or(0, |m| m.len()),
            modified_epoch: mod_ts,
        });
    }
    list.sort_by(|a, b| b.modified_epoch.cmp(&a.modified_epoch).then_with(|| a.name.cmp(&b.name)));
    list
}

pub fn read_image_data_url(path: &Path) -> Result<String> {
    let meta = fs::metadata(path).context("Reading image metadata")?;
    ensure!(meta.len() <= 24 * 1024 * 1024, "Image exceeds 24 MiB preview limit");
    let bytes = fs::read(path).context("Reading image file")?;
    let mime = match path.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "bmp" => "image/bmp",
        "webp" => "image/webp",
        _ => "image/png",
    };
    Ok(format!("data:{mime};base64,{}", encode_base64(&bytes)))
}

fn encode_base64(input: &[u8]) -> String {
    const TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        out.push(TBL[((n >> 18) & 0x3f) as usize] as char);
        out.push(TBL[((n >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 { TBL[((n >> 6) & 0x3f) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TBL[(n & 0x3f) as usize] as char } else { '=' });
    }
    out
}

