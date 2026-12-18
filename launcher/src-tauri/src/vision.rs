use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::NamedTempFile;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    Status,
    Configure { control: Control },
    Capture,
    Sequence,
    Analyze,
    Inspect,
    Export { destination: PathBuf },
    Connect { images: bool },
}

#[derive(Deserialize, Serialize)]
#[serde(default)]
pub struct Control {
    enabled: bool,
    interval_secs: u32,
    hotkey: String,
    max_frames: usize,
}

impl Default for Control {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_secs: 5,
            hotkey: "F8".into(),
            max_frames: 30,
        }
    }
}

impl Control {
    fn save(&self, dir: &Path) -> Result<()> {
        ensure!(
            matches!(self.interval_secs, 0 | 1 | 3 | 5 | 10 | 30),
            "Invalid capture interval"
        );
        ensure!((1..=120).contains(&self.max_frames), "Keep 1 to 120 frames");
        ensure!(
            (1..=12).any(|n| self.hotkey == format!("F{n}")),
            "Use F1 to F12"
        );
        fs::create_dir_all(dir)?;
        let mut temp = NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut temp, self)?;
        temp.flush()?;
        temp.persist(dir.join("control.json"))?;
        if !self.enabled {
            for name in ["capture", "sequence"] {
                if let Err(e) = fs::remove_file(dir.join(name))
                    && e.kind() != std::io::ErrorKind::NotFound
                {
                    return Err(e.into());
                }
            }
        }
        Ok(())
    }
}

fn directory(exe: &Path) -> Result<PathBuf> {
    let root = crate::process::runtime_dir(exe)?;
    let dir = std::env::var_os("LARP_VISION_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("vision"));
    ensure!(dir.is_absolute(), "Use an absolute LARP_VISION_DIR");
    Ok(dir)
}

fn regular(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

fn read_json(path: &Path) -> Result<Value> {
    ensure!(regular(path), "Missing {}", path.display());
    let file = File::open(path)?;
    ensure!(
        file.metadata()?.len() <= 4 * 1024 * 1024,
        "Diagnostic JSON exceeds 4 MiB"
    );
    Ok(serde_json::from_reader(file)?)
}

fn control(dir: &Path) -> Control {
    read_json(&dir.join("control.json"))
        .and_then(|v| Ok(serde_json::from_value(v)?))
        .unwrap_or_default()
}

pub fn disarm(exe: &Path) {
    if let Ok(dir) = directory(exe)
        && dir.join("control.json").is_file()
    {
        let mut settings = control(&dir);
        if settings.enabled || dir.join("capture").exists() || dir.join("sequence").exists() {
            settings.enabled = false;
            if let Err(error) = settings.save(&dir) {
                eprintln!("Vision could not stop monitoring: {error}");
            }
        }
    }
}

fn frames(dir: &Path) -> Result<Vec<String>> {
    if !dir.try_exists()? {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some(id) = stem.strip_prefix("frame-") else {
            continue;
        };
        if !id.is_empty()
            && id.bytes().all(|b| b.is_ascii_digit())
            && regular(&path)
            && regular(&path.with_extension("png"))
        {
            found.push((path.metadata()?.modified()?, stem.to_owned()));
        }
    }
    found.sort_unstable_by(|a, b| b.cmp(a));
    Ok(found.into_iter().take(120).map(|(_, name)| name).collect())
}

fn export(dir: &Path, destination: &Path, names: &[String]) -> Result<()> {
    ensure!(!names.is_empty(), "Capture a frame first");
    ensure!(
        destination
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("zip")),
        "Choose a ZIP destination"
    );
    let mut tmp = NamedTempFile::new_in(destination.parent().context("Missing export directory")?)?;
    let mut zip = zip::ZipWriter::new(&mut tmp);
    let opts =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut remaining = 2u64 * 1024 * 1024 * 1024;
    let mut files: Vec<_> = names
        .iter()
        .flat_map(|stem| [format!("{stem}.json"), format!("{stem}.png")])
        .collect();
    if let Ok(report) = read_json(&dir.join("report.json"))
        && let Some(stem) = report["screenshot"]
            .as_str()
            .and_then(|s| s.strip_suffix(".png"))
        && names.iter().any(|name| name == stem)
        && let Ok(frame) = read_json(&dir.join(format!("{stem}.json")))
        && !frame["session"].is_null()
        && report["telemetry"]["session"] == frame["session"]
        && report["frame"] == frame["frame"]
    {
        files.push("report.json".to_owned());
        if !report["comparison"].is_null() && regular(&dir.join("difference.png")) {
            files.push("difference.png".to_owned());
        }
    }
    for name in files {
        let path = dir.join(&name);
        ensure!(
            regular(&path),
            "Frame changed during export. Stop monitoring and retry."
        );
        zip.start_file(name, opts)?;
        let bytes = std::io::copy(&mut File::open(path)?.take(remaining + 1), &mut zip)?;
        remaining = remaining
            .checked_sub(bytes)
            .context("Bundle exceeds 2 GiB. Keep fewer frames.")?;
    }
    zip.finish()?;
    tmp.persist(destination)?;
    Ok(())
}

pub fn run(base: &Path, exe: &Path, action: Action) -> Result<Value> {
    let dir = directory(exe)?;
    let mut detail = Value::Null;
    match action {
        Action::Status => {}
        Action::Configure { control } => control.save(&dir)?,
        Action::Capture | Action::Sequence => {
            ensure!(control(&dir).enabled, "Start monitoring first");
            let marker = if matches!(action, Action::Capture) {
                "capture"
            } else {
                "sequence"
            };
            File::create_new(dir.join(marker))
                .context("Could not queue request. Check for a pending capture.")?;
        }
        Action::Analyze => {
            let mut cmd = Command::new(crate::validator::find_validator_exe(base, exe)?);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            let result = cmd.arg("vision").arg(&dir).output()?;
            ensure!(
                result.status.success(),
                "Vision analysis failed. {}",
                String::from_utf8_lossy(&result.stderr)
            );
            detail = read_json(&dir.join("report.json"))?;
        }
        Action::Inspect => {
            let names = frames(&dir)?;
            let name = names.first().context("Capture a frame first")?;
            let frame = read_json(&dir.join(format!("{name}.json")))?;
            ensure!(!frame["rt"].is_null(), "No RT telemetry in this frame");
            detail = json!({"frame":frame["frame"],"rt":frame["rt"]});
        }
        Action::Export { destination } => export(&dir, &destination, &frames(&dir)?)?,
        Action::Connect { images } => {
            let binary = [exe.parent().unwrap(), base]
                .into_iter()
                .map(|p| p.join("luffy-vision.exe"))
                .find(|p| p.is_file())
                .context("Install luffy-vision.exe beside Luffy.exe")?;
            let mut args = vec!["--dir", dir.to_str().context("Invalid Vision path")?];
            if images {
                args.push("--allow-images");
            }
            detail = json!({"mcpServers":{"luffy-vision":{"command":binary,"args":args}}});
        }
    }
    let names = frames(&dir)?;
    Ok(
        json!({"directory":dir,"control":control(&dir),"count":names.len(),"latest":names.first(),"detail":detail}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitoring_is_opt_in_and_stop_removes_pending_requests() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        assert!(!control(dir).enabled);
        fs::write(dir.join("control.json"), br#"{"enabled":true}"#).unwrap();
        assert!(control(dir).enabled);
        assert_eq!(control(dir).interval_secs, 5);
        let mut settings = Control {
            enabled: true,
            interval_secs: 0,
            ..Control::default()
        };
        settings.save(dir).unwrap();
        assert!(control(dir).enabled);
        for name in ["capture", "sequence"] {
            File::create(dir.join(name)).unwrap();
        }
        settings.enabled = false;
        settings.save(dir).unwrap();
        assert!(!control(dir).enabled);
        assert!(!dir.join("capture").exists() && !dir.join("sequence").exists());
        settings.interval_secs = 4;
        assert!(settings.save(dir).is_err());
        settings.interval_secs = 10;
        settings.hotkey = "F13".into();
        assert!(settings.save(dir).is_err());
        settings.hotkey = "F1".into();
        settings.max_frames = 121;
        assert!(settings.save(dir).is_err());
    }

    #[test]
    fn exports_only_paired_frames_and_diagnostics() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        for name in [
            "frame-001.json",
            "frame-001.png",
            "frame-2.json",
            "frame-x.json",
            "frame-x.png",
            "control.json",
            "other.png",
            "report.json",
        ] {
            fs::write(dir.join(name), b"data").unwrap();
        }
        let target = dir.join("bundle.zip");
        let names = frames(dir).unwrap();
        assert_eq!(names, ["frame-001"]);
        let report =
            json!({"screenshot":"frame-001.png", "frame":1, "telemetry":{"session":"test"}});
        fs::write(dir.join("report.json"), report.to_string()).unwrap();
        fs::write(
            dir.join("frame-001.json"),
            r#"{"frame":1,"session":"another"}"#,
        )
        .unwrap();
        export(dir, &target, &names).unwrap();
        assert_eq!(
            zip::ZipArchive::new(File::open(&target).unwrap())
                .unwrap()
                .len(),
            2
        );
        fs::write(
            dir.join("frame-001.json"),
            r#"{"frame":1,"session":"test"}"#,
        )
        .unwrap();
        export(dir, &target, &names).unwrap();
        let mut zip = zip::ZipArchive::new(File::open(target).unwrap()).unwrap();
        assert_eq!(zip.len(), 3);
        for name in ["frame-001.json", "frame-001.png", "report.json"] {
            assert!(zip.by_name(name).is_ok());
        }
    }
}
