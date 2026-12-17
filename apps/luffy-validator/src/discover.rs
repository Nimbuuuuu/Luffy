use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::json::Json;

#[derive(Debug, Clone)]
pub struct DiscoveredProcess {
    pub pid: u32,
    pub parent_pid: u32,
    pub name: String,
    pub exe_path: Option<String>,
    pub priority: u8,
}

#[derive(Debug, Clone)]
pub struct AutoDiscovery {
    pub data_dir: Option<PathBuf>,
    pub cache_dir: Option<PathBuf>,
    pub runtime_exe: Option<PathBuf>,
    pub runtime_log: Option<PathBuf>,
    pub validator_jsonl: Option<PathBuf>,
    pub presentmon_exe: Option<PathBuf>,
    pub presentmon_kind: String,
    pub presentmon_can_run_direct: bool,
    pub presentmon_access_note: String,
    pub running_processes: Vec<DiscoveredProcess>,
    pub active_pid: Option<u32>,
    pub active_process_name: Option<String>,
}

impl AutoDiscovery {
    pub fn to_json(&self) -> Json {
        let procs = self
            .running_processes
            .iter()
            .map(|p| {
                Json::obj(vec![
                    ("pid", Json::Num(f64::from(p.pid))),
                    ("parentPid", Json::Num(f64::from(p.parent_pid))),
                    ("name", Json::Str(p.name.clone())),
                    (
                        "exePath",
                        p.exe_path
                            .as_ref()
                            .map_or(Json::Null, |s| Json::Str(s.clone())),
                    ),
                ])
            })
            .collect();
        let path_json = |p: &Option<PathBuf>| {
            p.as_ref()
                .map_or(Json::Null, |x| Json::Str(x.display().to_string()))
        };
        Json::obj(vec![
            ("dataDir", path_json(&self.data_dir)),
            ("cacheDir", path_json(&self.cache_dir)),
            ("runtimeExe", path_json(&self.runtime_exe)),
            ("runtimeLog", path_json(&self.runtime_log)),
            ("validatorJsonl", path_json(&self.validator_jsonl)),
            ("presentmonExe", path_json(&self.presentmon_exe)),
            ("presentmonKind", Json::Str(self.presentmon_kind.clone())),
            (
                "presentmonCanRunDirect",
                Json::Bool(self.presentmon_can_run_direct),
            ),
            (
                "presentmonAccessNote",
                Json::Str(self.presentmon_access_note.clone()),
            ),
            ("runningProcesses", Json::Arr(procs)),
            (
                "activePid",
                self.active_pid
                    .map_or(Json::Null, |id| Json::Num(f64::from(id))),
            ),
            (
                "activeProcessName",
                self.active_process_name
                    .as_ref()
                    .map_or(Json::Null, |n| Json::Str(n.clone())),
            ),
        ])
    }
}

pub fn discover_environment(
    hint_cache: Option<&Path>,
    hint_runtime: Option<&Path>,
    hint_game_dir: Option<&Path>,
) -> AutoDiscovery {
    let local_app = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let roaming_app = std::env::var_os("APPDATA").map(PathBuf::from);
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from));

    // Read real WaveLauncher config files (%APPDATA%\app.luffy.launcher\launcher-config.json, portable, legacy vodka)
    let mut cfg_roots = Vec::new();
    if let Some(ed) = &exe_dir {
        cfg_roots.push(ed.clone());
    }
    if let Some(ra) = &roaming_app {
        cfg_roots.push(ra.join("app.luffy.launcher"));
        cfg_roots.push(ra.join("app.skuza.vodka"));
    }
    if let Some(la) = &local_app {
        cfg_roots.push(la.join("app.luffy.launcher"));
        cfg_roots.push(la.join("app.skuza.vodka"));
    }

    let mut cfg_data: Option<PathBuf> = None;
    let mut cfg_cache: Option<PathBuf> = None;
    let mut cfg_runtime: Option<PathBuf> = None;
    let mut cfg_log_dirs: Vec<PathBuf> = Vec::new();
    for root in &cfg_roots {
        let cfg_file = root.join("launcher-config.json");
        if cfg_file.is_file()
            && let Ok(txt) = std::fs::read_to_string(&cfg_file)
            && let Ok(val) = Json::parse(&txt)
        {
            if let Some(paths) = val.get("paths") {
                if cfg_data.is_none()
                    && let Some(s) = paths.get("dataDir").and_then(Json::as_str).filter(|s| !s.is_empty())
                {
                    let p = PathBuf::from(s);
                    if p.is_dir() { cfg_data = Some(p); }
                }
                if cfg_cache.is_none()
                    && let Some(s) = paths.get("cacheDir").and_then(Json::as_str).filter(|s| !s.is_empty())
                {
                    let p = PathBuf::from(s);
                    if p.is_dir() { cfg_cache = Some(p); }
                }
                if cfg_runtime.is_none()
                    && let Some(s) = paths.get("larpExe").and_then(Json::as_str).filter(|s| !s.is_empty())
                {
                    let p = PathBuf::from(s);
                    if p.is_file() { cfg_runtime = Some(p); }
                }
            }
            cfg_log_dirs.push(root.join("logs"));
            cfg_log_dirs.push(root.join("validator-reports"));
        }
    }

    let data_dir = std::env::var_os("LARP_DATA_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .or(cfg_data)
        .or_else(|| local_app.as_ref().map(|d| d.join("larp").join("data")).filter(|p| p.is_dir()));

    let cache_dir = hint_cache
        .filter(|p| p.is_dir())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("LARP_CACHE_DIR")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .filter(|p| p.is_dir())
        })
        .or(cfg_cache)
        .or_else(|| {
            local_app
                .as_ref()
                .map(|d| d.join("larp").join("cache"))
                .filter(|p| p.is_dir())
        });

    let running_processes = find_luffy_processes();
    let active_proc = running_processes.first().cloned();

    let runtime_exe = hint_runtime
        .filter(|p| p.is_file())
        .map(PathBuf::from)
        .or_else(|| {
            active_proc
                .as_ref()
                .and_then(|p| p.exe_path.as_ref().map(PathBuf::from))
                .filter(|p| p.is_file())
        })
        .or(cfg_runtime)
        .or_else(|| find_runtime_exe(exe_dir.as_deref()));

    let mut log_search_dirs = cfg_log_dirs.clone();
    if let Some(d) = &local_app {
        log_search_dirs.push(d.join("larp").join("logs"));
        log_search_dirs.push(d.join("larp").join("data").join("logs"));
        log_search_dirs.push(d.join("larp").join("data"));
        log_search_dirs.push(d.join("larp"));
        log_search_dirs.push(d.join("vodka").join("logs"));
    }
    if let Some(d) = &data_dir {
        log_search_dirs.push(d.join("logs"));
        log_search_dirs.push(d.to_path_buf());
    }
    if let Some(g) = hint_game_dir {
        log_search_dirs.push(g.join("logs"));
    }
    if let Some(ed) = &exe_dir {
        log_search_dirs.push(ed.join("logs"));
    }
    let runtime_log = find_newest_matching(&log_search_dirs, &["launcher", "larp", "luffy", "vodka"], "log")
        .or_else(|| find_newest_matching(&log_search_dirs, &[], "log"));

    let mut jsonl_dirs = Vec::new();
    if let Some(v) = std::env::var_os("LARP_VALIDATOR_LOG").filter(|v| !v.is_empty()) {
        let p = PathBuf::from(v);
        if p.is_file()
            && let Some(parent) = p.parent()
        {
            jsonl_dirs.push(parent.to_path_buf());
        }
    }
    for r in &cfg_roots {
        let rep_dir = r.join("validator-reports");
        jsonl_dirs.push(rep_dir.clone());
        if let Ok(entries) = std::fs::read_dir(&rep_dir) {
            for e in entries.flatten() {
                if e.path().is_dir() && e.file_name().to_string_lossy().starts_with("capture-") {
                    jsonl_dirs.push(e.path());
                }
            }
        }
    }
    if let Some(d) = &local_app {
        jsonl_dirs.push(d.join("larp").join("validator"));
        jsonl_dirs.push(d.join("larp").join("validator-reports"));
        jsonl_dirs.push(d.join("larp").join("data"));
    }
    if let Some(ed) = &exe_dir {
        jsonl_dirs.push(ed.clone());
        jsonl_dirs.push(ed.join("validator-reports"));
    }
    let validator_jsonl = std::env::var_os("LARP_VALIDATOR_LOG")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .or_else(|| find_newest_matching(&jsonl_dirs, &["validator", "telemetry"], "jsonl"))
        .or_else(|| find_newest_matching(&jsonl_dirs, &[], "jsonl"));

    let (presentmon_exe, presentmon_kind) =
        find_presentmon(exe_dir.as_deref(), local_app.as_deref());
    let (presentmon_can_run_direct, presentmon_access_note) = check_etw_capture_access();

    AutoDiscovery {
        data_dir,
        cache_dir,
        runtime_exe,
        runtime_log,
        validator_jsonl,
        presentmon_exe,
        presentmon_kind,
        presentmon_can_run_direct,
        presentmon_access_note,
        active_pid: active_proc.as_ref().map(|p| p.pid),
        active_process_name: active_proc.map(|p| p.name),
        running_processes,
    }
}

fn find_runtime_exe(exe_dir: Option<&Path>) -> Option<PathBuf> {
    let names = ["Luffy.Dev.exe", "Luffy.exe", "vodka.exe"];
    for dir in [
        exe_dir,
        Some(Path::new("dist/Luffy-win64")),
        Some(Path::new("target/diag")),
        Some(Path::new("target/release")),
    ]
    .into_iter()
    .flatten()
    {
        for name in names {
            let cand = dir.join(name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

pub fn find_presentmon(exe_dir: Option<&Path>, local_app: Option<&Path>) -> (Option<PathBuf>, String) {
    let mut cands: Vec<(PathBuf, &str)> = Vec::new();
    for dir in [exe_dir, Some(Path::new("dist/Luffy-win64"))].into_iter().flatten() {
        cands.push((dir.join("PresentMon-2.6.1-x64.exe"), "Official Intel PresentMon 2.6.1"));
        cands.push((dir.join("PresentMon.exe"), "Bundled PresentMon"));
    }
    if let Some(la) = local_app {
        cands.push((
            la.join("larp").join("tools").join("PresentMon-2.6.1-x64.exe"),
            "Official Intel PresentMon 2.6.1",
        ));
        cands.push((la.join("larp").join("tools").join("PresentMon.exe"), "PresentMon"));
    }
    if let Some(path_env) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_env) {
            for name in ["PresentMon-2.6.1-x64.exe", "PresentMon.exe", "PresentMon_x64.exe"] {
                cands.push((dir.join(name), "PATH PresentMon"));
            }
        }
    }
    for root in [
        r"C:\Program Files\PresentMon",
        r"C:\Program Files\Intel\PresentMon",
    ] {
        let base = Path::new(root);
        if base.is_dir() {
            cands.push((base.join("PresentMon.exe"), "Intel PresentMon"));
            cands.push((base.join("PresentMon-x64.exe"), "Intel PresentMon"));
            if let Ok(rd) = std::fs::read_dir(base) {
                for e in rd.flatten() {
                    let p = e.path();
                    if let Some(name) = p.file_name().and_then(|s| s.to_str())
                        && name.to_ascii_lowercase().starts_with("presentmon")
                        && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe"))
                    {
                        cands.push((p, "Intel PresentMon"));
                    }
                }
            }
        }
    }
    cands.push((
        PathBuf::from(r"C:\Program Files\NVIDIA Corporation\FrameViewSDK\bin\PresentMon_x64.exe"),
        "NVIDIA FrameView SDK PresentMon",
    ));

    for (path, label) in cands {
        if path.is_file() {
            return (Some(path), label.to_owned());
        }
    }
    (None, "Not installed".to_owned())
}

fn find_newest_matching(dirs: &[PathBuf], prefer_substrings: &[&str], ext: &str) -> Option<PathBuf> {
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
                continue;
            }
            let name = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            // Skip frame-gen status/wrapper clutter unless nothing else matches
            if !prefer_substrings.is_empty()
                && !prefer_substrings.iter().any(|sub| name.contains(sub))
            {
                continue;
            }
            if let Ok(meta) = entry.metadata()
                && meta.len() > 0
                && let Ok(mtime) = meta.modified()
            {
                if best.as_ref().is_none_or(|(t, _)| mtime > *t) {
                    best = Some((mtime, p));
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

pub fn find_luffy_processes() -> Vec<DiscoveredProcess> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };

    let mut found = Vec::new();
    let self_pid = std::process::id();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return found;
        };
        let mut pe = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut pe).is_ok() {
            loop {
                let end = pe
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(pe.szExeFile.len());
                let name = String::from_utf16_lossy(&pe.szExeFile[..end]);
                let lower = name.to_ascii_lowercase();
                let prio = match lower.as_str() {
                    "game_scarlett_master.exe" => 1,
                    "luffy.dev.exe" => 2,
                    "luffy.exe" => 3,
                    "vodka.exe" => 4,
                    _ => 0,
                };
                if prio > 0 && pe.th32ProcessID != self_pid {
                    let mut exe_path = None;
                    if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pe.th32ProcessID) {
                        let mut buf = vec![0u16; 512];
                        let mut len = buf.len() as u32;
                        if QueryFullProcessImageNameW(
                            h,
                            PROCESS_NAME_WIN32,
                            windows::core::PWSTR(buf.as_mut_ptr()),
                            &mut len,
                        )
                        .is_ok()
                        {
                            exe_path = Some(String::from_utf16_lossy(&buf[..len as usize]));
                        }
                        let _ = CloseHandle(h);
                    }
                    found.push(DiscoveredProcess {
                        pid: pe.th32ProcessID,
                        parent_pid: pe.th32ParentProcessID,
                        name,
                        exe_path,
                        priority: prio,
                    });
                }
                if Process32NextW(snap, &mut pe).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    found.sort_by_key(|p| (p.priority, p.pid));
    found
}

fn check_etw_capture_access() -> (bool, String) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let mut is_elevated = false;
    unsafe {
        let mut token = windows::Win32::Foundation::HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_ok() {
            let mut elev = TOKEN_ELEVATION::default();
            let mut out_len = 0u32;
            if GetTokenInformation(
                token,
                TokenElevation,
                Some((&raw mut elev).cast()),
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut out_len,
            )
            .is_ok()
            {
                is_elevated = elev.TokenIsElevated != 0;
            }
            let _ = CloseHandle(token);
        }
    }
    if is_elevated {
        return (true, "Running elevated (direct ETW PresentMon capture enabled)".into());
    }

    // Check if user belongs to "Performance Log Users" via `whoami /groups`
    if let Ok(out) = std::process::Command::new("whoami").arg("/groups").output()
        && out.status.success()
    {
        let txt = String::from_utf8_lossy(&out.stdout);
        if txt.contains("Performance Log Users") || txt.contains("S-1-5-32-559") {
            return (
                true,
                "Member of Performance Log Users (direct non-admin ETW capture enabled)".into(),
            );
        }
    }

    (
        false,
        "Standard UAC token without Performance Log Users group; PresentMon ETW capture will request UAC elevation or use in-process Luffy Validator JSONL timestamps."
            .into(),
    )
}
