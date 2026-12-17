//! CLI & offline companion for **Luffy Inspector** (`live-status.json`,
//! `inspector-events.jsonl`, captured `bundles/bug-*` and `bundles/diag-*`,
//! and external IPC `command.json` triggers for manual & AI-assisted playtesting).

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::json::Json;

pub fn resolve_inspector_dir(explicit: Option<&Path>, data_dir: Option<&Path>) -> PathBuf {
    if let Some(p) = explicit {
        return p.to_path_buf();
    }
    if let Some(env) = std::env::var_os("LARP_INSPECTOR_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
    {
        return env;
    }
    if let Some(d) = data_dir {
        let cand = d.join("inspector");
        if cand.exists() {
            return cand;
        }
    }
    if let Some(val_log) = std::env::var_os("LARP_VALIDATOR_LOG")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        && let Some(parent) = val_log.parent()
    {
        let cand = parent.join("inspector");
        if cand.exists() {
            return cand;
        }
    }
    if let Some(la) = std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
    {
        let luffy_dir = la.join("Luffy").join("inspector");
        if luffy_dir.exists() {
            return luffy_dir;
        }
        let larp_dir = la.join("larp").join("data").join("inspector");
        if larp_dir.exists() {
            return larp_dir;
        }
        return luffy_dir;
    }
    PathBuf::from("inspector")
}

pub fn send_command(
    dir: &Path,
    action: &str,
    label: Option<&str>,
    reason: Option<&str>,
    enabled: Option<bool>,
) -> Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let mut pairs: Vec<(&str, Json)> = vec![("action", Json::Str(action.to_owned()))];
    if let Some(l) = label.filter(|s| !s.is_empty()) {
        pairs.push(("label", Json::Str(l.to_owned())));
    }
    if let Some(r) = reason.filter(|s| !s.is_empty()) {
        pairs.push(("reason", Json::Str(r.to_owned())));
    }
    if let Some(b) = enabled {
        pairs.push(("enabled", Json::Bool(b)));
    }
    pairs.push(("source", Json::Str("luffy-validator-cli".to_owned())));
    let json = Json::obj(pairs).to_pretty();
    let cmd_path = dir.join("command.json");
    let tmp = dir.join("command.json.tmp");
    fs::write(&tmp, json.as_bytes()).with_context(|| format!("Writing {}", tmp.display()))?;
    fs::rename(&tmp, &cmd_path).with_context(|| format!("Renaming to {}", cmd_path.display()))?;
    Ok(cmd_path)
}

pub fn read_status(dir: &Path, tail_events: usize) -> Json {
    let live_path = dir.join("live-status.json");
    let live = fs::read_to_string(&live_path)
        .ok()
        .and_then(|s| Json::parse(&s).ok())
        .unwrap_or(Json::Null);

    let events_path = dir.join("inspector-events.jsonl");
    let mut events = Vec::new();
    if let Ok(txt) = fs::read_to_string(&events_path) {
        let lines: Vec<&str> = txt.lines().filter(|l| !l.trim().is_empty()).collect();
        let start = lines.len().saturating_sub(tail_events);
        for line in &lines[start..] {
            if let Ok(val) = Json::parse(line) {
                events.push(val);
            }
        }
    }

    let mut bundles = Vec::new();
    let bundles_dir = dir.join("bundles");
    if let Ok(entries) = fs::read_dir(&bundles_dir) {
        let mut dirs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        dirs.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
        for bdir in dirs.into_iter().take(40) {
            let name = bdir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_owned();
            let kind = if name.starts_with("bug-") {
                "bug"
            } else if name.starts_with("diag-") {
                "diag"
            } else {
                "bundle"
            };
            let meta = fs::read_to_string(bdir.join("metadata.json"))
                .ok()
                .and_then(|s| Json::parse(&s).ok())
                .unwrap_or(Json::Null);
            let screenshot = bdir.join("screenshot.png");
            bundles.push(Json::obj(vec![
                ("name", Json::Str(name)),
                ("kind", Json::Str(kind.to_owned())),
                ("path", Json::Str(bdir.display().to_string())),
                ("hasScreenshot", Json::Bool(screenshot.is_file())),
                ("screenshotPath", if screenshot.is_file() {
                    Json::Str(screenshot.display().to_string())
                } else {
                    Json::Null
                }),
                ("metadata", meta),
            ]));
        }
    }

    Json::obj(vec![
        ("inspectorDir", Json::Str(dir.display().to_string())),
        ("liveStatusExists", Json::Bool(live_path.is_file())),
        ("liveStatus", live),
        ("recentEvents", Json::Arr(events)),
        ("bundles", Json::Arr(bundles)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn send_command_and_read_status_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("luffy_val_insp_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("bundles/bug-123")).unwrap();
        fs::write(tmp.join("live-status.json"), r#"{"pid":42,"recording_active":true}"#).unwrap();
        fs::write(
            tmp.join("inspector-events.jsonl"),
            "{\"kind\":\"anomaly\",\"anomaly\":\"severe_frame_spike\"}\n{\"kind\":\"scene_marker\",\"label\":\"test\"}\n",
        )
        .unwrap();
        fs::write(
            tmp.join("bundles/bug-123/metadata.json"),
            r#"{"bundle_kind":"bug","reason":"unit"}"#,
        )
        .unwrap();

        let status = read_status(&tmp, 10);
        assert_eq!(status.get("liveStatusExists").and_then(Json::as_bool), Some(true));
        assert_eq!(status.get("recentEvents").and_then(Json::as_arr).unwrap().len(), 2);
        assert_eq!(status.get("bundles").and_then(Json::as_arr).unwrap().len(), 1);

        let cmd_path = send_command(&tmp, "capture_bug", None, Some("cli_test"), None).unwrap();
        assert!(cmd_path.is_file());
        let parsed = Json::parse(&fs::read_to_string(&cmd_path).unwrap()).unwrap();
        assert_eq!(parsed.get("action").and_then(Json::as_str), Some("capture_bug"));
        assert_eq!(parsed.get("reason").and_then(Json::as_str), Some("cli_test"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
