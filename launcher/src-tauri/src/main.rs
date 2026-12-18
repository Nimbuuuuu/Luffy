#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bindings;
mod config;
mod cpu;
mod hardware;
mod mods;
mod pcsetup;
mod process;
mod runtimes;
mod save_import;
mod settings;
mod updater;
mod validator;
mod vision;

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use anyhow::{Context, Result, ensure};
use config::{Config, LaunchOptions, validate_path};
use serde::Serialize;
use settings::Values;
use tauri::{AppHandle, Manager, State, WindowEvent, async_runtime};

#[derive(Clone)]
struct Launcher {
    base: PathBuf,
    operations: Arc<Mutex<()>>,
    settings_io: Arc<Mutex<bool>>,
    runner: process::Runner,
    validator: validator::ValidatorRunner,
}

type Reply<T> = std::result::Result<T, String>;

fn reply<T>(result: Result<T>) -> Reply<T> {
    result.map_err(|error| format!("{error:#}"))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Bootstrap {
    app_version: String,
    system_language: Option<String>,
    config: Config,
    config_path: PathBuf,
    default_launch: LaunchOptions,
    single_key_actions: &'static [&'static str],
    definitions: Vec<settings::Definition>,
    notice: Option<String>,
    initial_tab: Option<String>,
}

#[tauri::command]
fn bootstrap(state: State<'_, Launcher>) -> Bootstrap {
    let (config, notice) = match Config::load(&state.base) {
        Ok(config) => (config, None),
        Err(error) => (Config::initial(&state.base), Some(format!("{error:#}"))),
    };
    let initial_tab = std::env::args()
        .collect::<Vec<_>>()
        .windows(2)
        .find_map(|w| (w[0] == "--tab").then(|| w[1].clone()));
    Bootstrap {
        app_version: updater::CURRENT_VERSION.to_owned(),
        system_language: config::system_language(),
        config,
        config_path: state.base.join("launcher-config.json"),
        default_launch: LaunchOptions::default(),
        single_key_actions: bindings::SINGLE_KEY_ACTIONS,
        definitions: settings::definitions(),
        notice,
        initial_tab,
    }
}

#[tauri::command]
fn hardware_info() -> hardware::Hardware {
    hardware::detect()
}

#[tauri::command]
fn check_path(key: String, path: PathBuf) -> Reply<()> {
    reply(validate_path(&key, &path))
}

// The mutex serializes saves. A transition to frozen waits for the last
// writer, then releases the mutex so a late IPC cannot block the UI thread
// (including CloseRequested) during a download.
fn settings_write(io: &Mutex<bool>) -> Reply<std::sync::MutexGuard<'_, bool>> {
    let frozen = io.lock().unwrap();
    if *frozen {
        return Err("An update is in progress".into());
    }
    Ok(frozen)
}

fn freeze_for_update<T>(io: &Mutex<bool>, update: impl FnOnce() -> Result<T>) -> Result<T> {
    *io.lock().unwrap() = true;
    let result = update();
    // On success the replacement process owns settings from now on.
    if result.is_err() {
        *io.lock().unwrap() = false;
    }
    result
}

#[test]
fn updater_drains_saves_rejects_late_writes_and_reopens_only_on_failure() {
    let io = Mutex::new(false);
    let writer = settings_write(&io).unwrap();
    std::thread::scope(|scope| {
        let child = scope.spawn(|| freeze_for_update(&io, || -> Result<()> {
            assert!(settings_write(&io).is_err());
            anyhow::bail!("simulated update failure")
        }));
        assert!(!child.is_finished());
        drop(writer);
        assert!(child.join().unwrap().is_err());
    });
    assert!(settings_write(&io).is_ok());
    freeze_for_update(&io, || Ok(())).unwrap();
    assert!(settings_write(&io).is_err());
}

#[tauri::command]
fn save_config(state: State<'_, Launcher>, config: Config) -> Reply<()> {
    let _lock = settings_write(&state.settings_io)?;
    reply(config.save(&state.base))
}

#[tauri::command]
fn load_settings(state: State<'_, Launcher>, data_dir: PathBuf) -> Reply<Values> {
    let _lock = state.settings_io.lock().unwrap();
    reply(config::data_dir(&data_dir).and_then(|dir| settings::load(&dir)))
}

#[tauri::command]
fn save_settings(state: State<'_, Launcher>, data_dir: PathBuf, changes: Values) -> Reply<Values> {
    let _lock = settings_write(&state.settings_io)?;
    reply(config::data_dir(&data_dir).and_then(|dir| settings::save(&dir, &changes)))
}

#[tauri::command]
fn load_bindings(
    state: State<'_, Launcher>,
    bindings_path: PathBuf,
    game_dir: PathBuf,
) -> Reply<bindings::BindingsPayload> {
    let _lock = state.settings_io.lock().unwrap();
    let target = bindings::resolve_path(&bindings_path, &game_dir, &state.base);
    reply(bindings::load(&target))
}

#[tauri::command]
fn save_bindings(
    state: State<'_, Launcher>,
    bindings_path: PathBuf,
    game_dir: PathBuf,
    bindings: bindings::Bindings,
) -> Reply<bindings::BindingsPayload> {
    let _lock = settings_write(&state.settings_io)?;
    let target = bindings::resolve_path(&bindings_path, &game_dir, &state.base);
    reply(bindings::save(&target, bindings))
}

#[tauri::command]
fn reset_bindings(
    state: State<'_, Launcher>,
    bindings_path: PathBuf,
    game_dir: PathBuf,
) -> Reply<bindings::BindingsPayload> {
    let _lock = settings_write(&state.settings_io)?;
    let target = bindings::resolve_path(&bindings_path, &game_dir, &state.base);
    reply(bindings::reset(&target))
}

#[tauri::command]
fn start_process(
    app: AppHandle,
    state: State<'_, Launcher>,
    config: Config,
    kind: process::Kind,
    changes: Values,
) -> Reply<()> {
    let _operation = state
        .operations
        .try_lock()
        .map_err(|_| "Runtime installation is in progress".to_owned())?;
    let _settings = state.settings_io.lock().unwrap();
    reply(state.runner.start(app, &state.base, config, kind, changes))
}

#[tauri::command]
fn stop_process(state: State<'_, Launcher>) -> Reply<()> {
    reply(state.runner.stop())
}

#[tauri::command]
async fn runtime_status(larp_exe: PathBuf) -> Reply<Vec<runtimes::Status>> {
    async_runtime::spawn_blocking(move || {
        let root = process::runtime_dir(&larp_exe).ok();
        runtimes::list(root.as_deref())
    })
    .await
    .map_err(|error| error.to_string())
}

fn runtime_operation(
    state: &Launcher,
    exe: &Path,
    action: impl FnOnce(&Path) -> Result<()>,
) -> Result<Vec<runtimes::Status>> {
    let _operation = state
        .operations
        .try_lock()
        .map_err(|_| anyhow::anyhow!("An installation is already in progress"))?;
    ensure!(
        !state.runner.busy(),
        "Stop the current LARP operation before installing runtimes"
    );
    let root = process::runtime_dir(exe)?;
    action(&root)?;
    Ok(runtimes::list(Some(&root)))
}

#[tauri::command]
async fn install_runtimes(
    app: AppHandle,
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
    id: Option<String>,
) -> Reply<Vec<runtimes::Status>> {
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || {
        reply(runtime_operation(&state, &larp_exe, |root| {
            runtimes::install(&app, root, id.as_deref())
        }))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn import_runtime(
    app: AppHandle,
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
    id: String,
    files: Vec<PathBuf>,
) -> Reply<Vec<runtimes::Status>> {
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || {
        reply(runtime_operation(&state, &larp_exe, |root| {
            runtimes::import(&app, root, &id, &files)
        }))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn check_update(
    state: State<'_, Launcher>,
    channel: Option<String>,
    custom_manifest_url: Option<String>,
    larp_exe: Option<PathBuf>,
) -> Reply<updater::UpdateInfo> {
    let base = state.base.clone();
    let chan = updater::ReleaseChannel::parse(channel.as_deref().unwrap_or_default());
    async_runtime::spawn_blocking(move || {
        let root = larp_exe.as_deref().and_then(Path::parent).unwrap_or(&base);
        reply(updater::check_with_channel(Some(root), chan, custom_manifest_url.as_deref()))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn verify_installation(
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
) -> Reply<updater::InstallHealthReport> {
    let base = state.base.clone();
    async_runtime::spawn_blocking(move || reply(updater::verify_installation(&base, &larp_exe)))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn previous_releases() -> Reply<Vec<updater::UpdateInfo>> {
    async_runtime::spawn_blocking(|| reply(updater::previous_releases()))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn install_update(
    app: AppHandle,
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
    version: Option<String>,
    expected_version: Option<String>,
    repair: Option<bool>,
) -> Reply<updater::UpdateInfo> {
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || {
        reply((|| {
            let _operation = state
                .operations
                .try_lock()
                .map_err(|_| anyhow::anyhow!("Another installation or update is already in progress"))?;
            ensure!(
                !state.runner.busy(),
                "Stop Luffy before installing an update"
            );
            freeze_for_update(&state.settings_io, || {
                updater::install_and_restart(&app, &state.base, &larp_exe, version.as_deref(), expected_version.as_deref(), repair.unwrap_or(false))
            })
        })())
    })
    .await
    .map_err(|error| error.to_string())?
}

/// The folder `Luffy.exe` runs from (its runtimes, the MFG ini), or the
/// launcher's own folder when Luffy.exe is not chosen yet.
fn runtime_root(state: &Launcher, config: &Config) -> PathBuf {
    process::runtime_dir(&config.paths.larp_exe).unwrap_or_else(|_| state.base.clone())
}

#[tauri::command]
async fn pc_checks(state: State<'_, Launcher>, config: Config, console: String, texture: String) -> Reply<Vec<pcsetup::Check>> {
    let root = runtime_root(&state, &config);
    async_runtime::spawn_blocking(move || pcsetup::run_checks(&config, &root, &console, &texture))
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn pc_fix(state: State<'_, Launcher>, config: Config, id: String) -> Reply<String> {
    let root = runtime_root(&state, &config);
    let result = async_runtime::spawn_blocking(move || pcsetup::apply(&id, &config, &root))
        .await
        .map_err(|error| error.to_string())?;
    reply(result)
}

#[tauri::command]
fn find_saves(data_dir: PathBuf, extra: Option<PathBuf>) -> Vec<pcsetup::SaveSource> {
    pcsetup::find_saves(&data_dir, extra.as_deref())
}

#[tauri::command]
fn import_saves(state: State<'_, Launcher>, source: PathBuf, data_dir: PathBuf) -> Reply<String> {
    // Match start_process's lock order and hold both locks through the swap.
    let _operation = state
        .operations
        .try_lock()
        .map_err(|_| "Another launcher operation is in progress".to_owned())?;
    let _settings = state.settings_io.lock().unwrap();
    if state.runner.busy() {
        return Err("Stop the current operation before importing saves.".into());
    }
    reply(save_import::import_saves(&source, &data_dir))
}

#[tauri::command]
async fn vision_action(
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
    action: vision::Action,
) -> Reply<serde_json::Value> {
    let base = state.base.clone();
    async_runtime::spawn_blocking(move || reply(vision::run(&base, &larp_exe, action)))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn validator_profiles(
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
    reference_profile: Option<String>,
) -> Reply<serde_json::Value> {
    let base = state.base.clone();
    async_runtime::spawn_blocking(move || {
        reply(validator::load_profiles(&base, &larp_exe, reference_profile.as_deref()))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn validator_start(
    app: AppHandle,
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
    request: validator::ValidatorRunRequest,
) -> Reply<()> {
    reply(validator::start_validation(
        app,
        state.validator.clone(),
        state.base.clone(),
        larp_exe,
        request,
    ))
}

#[tauri::command]
fn validator_stop(state: State<'_, Launcher>) -> Reply<()> {
    reply(validator::stop_validation(&state.validator))
}

#[tauri::command]
async fn validator_auto_discover(
    state: State<'_, Launcher>,
    config: Config,
) -> Reply<serde_json::Value> {
    let base = state.base.clone();
    let runner = state.runner.clone();
    async_runtime::spawn_blocking(move || reply(validator::auto_discover(&base, &config, &runner)))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn validator_install_presentmon(
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
) -> Reply<String> {
    let base = state.base.clone();
    async_runtime::spawn_blocking(move || {
        reply(validator::install_presentmon(&base, &larp_exe).map(|p| p.display().to_string()))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn validator_start_capture(
    app: AppHandle,
    state: State<'_, Launcher>,
    request: validator::CaptureStartRequest,
) -> Reply<()> {
    reply(validator::start_capture(
        app,
        state.validator.clone(),
        state.runner.clone(),
        state.base.clone(),
        request,
    ))
}

#[tauri::command]
fn validator_mark_scene(
    state: State<'_, Launcher>,
    scene: String,
) -> Reply<()> {
    reply(validator::mark_scene(&state.validator, &scene, "manual_marker"))
}

#[tauri::command]
fn validator_stop_capture(
    app: AppHandle,
    state: State<'_, Launcher>,
) -> Reply<()> {
    reply(validator::stop_capture(
        app,
        state.validator.clone(),
        state.runner.clone(),
        state.base.clone(),
    ))
}

#[tauri::command]
fn validator_generate_template(
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
    kind: String,
    destination: PathBuf,
) -> Reply<()> {
    reply(validator::generate_template(&state.base, &larp_exe, &kind, &destination))
}

#[tauri::command]
fn validator_export_bundle(
    state: State<'_, Launcher>,
    report_path: Option<PathBuf>,
    destination: PathBuf,
) -> Reply<String> {
    reply(
        validator::export_diagnostic_bundle(&state.base, report_path.as_deref(), &destination)
            .map(|p| p.display().to_string()),
    )
}

#[tauri::command]
async fn validator_compare_images(
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
    reference: String,
    capture: String,
    ref_meta: Option<String>,
    cap_meta: Option<String>,
) -> Reply<serde_json::Value> {
    let base = state.base.clone();
    async_runtime::spawn_blocking(move || {
        reply(validator::compare_images(
            &base,
            &larp_exe,
            &reference,
            &capture,
            ref_meta.as_deref(),
            cap_meta.as_deref(),
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn validator_compare_builds(
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
    baseline: String,
    candidate: String,
) -> Reply<serde_json::Value> {
    let base = state.base.clone();
    async_runtime::spawn_blocking(move || reply(validator::compare_builds(&base, &larp_exe, &baseline, &candidate)))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn validator_list_reports(state: State<'_, Launcher>) -> Vec<validator::ReportEntry> {
    validator::list_reports(&state.base)
}

#[tauri::command]
fn validator_read_text(path: PathBuf) -> Reply<String> {
    reply(fs::read_to_string(&path).with_context(|| format!("Reading {}", path.display())))
}

#[tauri::command]
fn validator_export_report(source: PathBuf, destination: PathBuf) -> Reply<()> {
    reply(fs::copy(&source, &destination).map(|_| ()).with_context(|| format!("Exporting to {}", destination.display())))
}

#[tauri::command]
fn validator_read_image_data_url(path: PathBuf) -> Reply<String> {
    reply(validator::read_image_data_url(&path))
}

#[tauri::command]
fn validator_open_reports_folder(state: State<'_, Launcher>) -> Reply<()> {
    reply((|| {
        let dir = validator::reports_dir(&state.base);
        fs::create_dir_all(&dir)?;
        let explorer = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .context("Windows folder not found")?
            .join("explorer.exe");
        process::command(explorer).arg(dir).spawn()?;
        Ok(())
    })())
}

#[tauri::command]
fn validator_inspector_status(
    state: State<'_, Launcher>,
    config: Config,
) -> serde_json::Value {
    validator::inspector_status(&state.base, &state.runner, &config)
}

#[tauri::command]
fn validator_inspector_arm(
    state: State<'_, Launcher>,
    request: validator::InspectorArmRequest,
) -> Reply<crate::process::InspectorLaunchConfig> {
    reply(validator::inspector_arm(&state.base, &state.runner, request))
}

#[tauri::command]
fn validator_inspector_command(
    state: State<'_, Launcher>,
    request: validator::InspectorCommandRequest,
) -> Reply<String> {
    reply(validator::inspector_command(&state.base, request))
}

#[tauri::command]
fn validator_inspector_read_bundle(bundle_dir: PathBuf) -> Reply<serde_json::Value> {
    reply(validator::inspector_read_bundle(&bundle_dir))
}

#[tauri::command]
fn list_mods(config: Config) -> mods::ModList {
    mods::list(&config)
}

// Serialize changes with Play, shader preparation, save imports and updates.
fn change_mod<T>(state: &Launcher, change: impl FnOnce() -> Result<T>) -> Reply<T> {
    let _operation = state.operations.try_lock()
        .map_err(|_| "Another launcher operation is in progress".to_owned())?;
    if state.runner.busy() {
        return Err("Stop the current operation before changing mods.".into());
    }
    reply(change())
}

#[tauri::command]
fn check_mods_dir(config: Config, path: PathBuf) -> Reply<PathBuf> {
    reply(mods::validate_extra_dir(&config, &path))
}

#[tauri::command]
fn toggle_mod(state: State<'_, Launcher>, config: Config, path: PathBuf, enabled: bool) -> Reply<PathBuf> {
    change_mod(&state, || mods::set_enabled(&config, &path, enabled))
}

#[tauri::command]
fn toggle_vise(state: State<'_, Launcher>, config: Config, enabled: bool) -> Reply<()> {
    change_mod(&state, || mods::set_vise_enabled(&config, enabled))
}

#[tauri::command]
fn toggle_vise_item(state: State<'_, Launcher>, config: Config, kind: String, name: String, enabled: bool) -> Reply<()> {
    change_mod(&state, || mods::set_vise_item_enabled(&config, &kind, &name, enabled))
}

#[tauri::command]
fn open_mods_folder(config: Config, kind: String) -> Reply<()> {
    reply((|| {
        let dir = mods::open_target(&config, &kind)?;
        open_directory(&dir)
    })())
}

fn open_directory(path: &Path) -> Result<()> {
    let explorer = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .context("The Windows folder could not be located")?
        .join("explorer.exe");
    process::command(explorer)
        .arg(path)
        .spawn()
        .with_context(|| format!("Opening {}", path.display()))?;
    Ok(())
}

#[tauri::command]
fn open_logs(state: State<'_, Launcher>) -> Reply<()> {
    let logs = state.base.join("logs");
    reply(fs::create_dir_all(&logs).context("Creating the logs folder").and_then(|_| open_directory(&logs)))
}

#[tauri::command]
fn open_cache(path: PathBuf) -> Reply<()> {
    reply((|| {
        validate_path("cacheDir", &path)?;
        ensure!(path.is_dir(), "The cache folder does not exist yet. Prepare shaders first.");
        open_directory(&path)
    })())
}

#[test]
fn open_cache_rejects_missing_or_relative_paths_without_creating_them() {
    let temp = tempfile::tempdir().unwrap();
    let missing = temp.path().join("missing");
    assert!(open_cache(missing.clone()).is_err());
    assert!(!missing.exists());
    assert!(open_cache(PathBuf::from(".")).is_err());
}

/// The build's identity (`build.rs`), kept in the executable as
/// `VODKA-BUILD-ID:<id>;` for scripts/build-release.ps1 to check.
#[used]
static BUILD_ID: &str = concat!("VODKA-BUILD-ID:", env!("VODKA_BUILD_ID"), ";");

#[cfg(windows)]
fn window_error_message(error: &str, runtime_available: bool) -> String {
    let mut message = format!("Luffy could not open the launcher window.\n\n{error}");
    if !runtime_available {
        message.push_str(
            "\n\nThe launcher uses Microsoft Edge WebView2 to display its interface. \
             Windows could not detect the runtime. Install or repair the Evergreen WebView2 Runtime, \
             then reopen the launcher.",
        );
    }
    message
}

#[cfg(windows)]
fn show_window_error(error: &tauri::Error) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    use windows::core::{HSTRING, w};

    let message = window_error_message(&error.to_string(), tauri::webview_version().is_ok());
    // The webview failed to open, so there is no parent window or web UI to show this error.
    unsafe {
        let _ = MessageBoxW(None, &HSTRING::from(message), w!("Luffy Launcher"), MB_OK | MB_ICONERROR);
    }
}

#[cfg(all(test, windows))]
#[test]
fn webview_guidance_only_appears_when_runtime_detection_fails() {
    let missing = window_error_message("window creation failed", false);
    assert!(missing.contains("window creation failed"));
    assert!(missing.contains("Evergreen WebView2 Runtime"));
    let other = window_error_message("access denied", true);
    assert!(other.contains("access denied"));
    assert!(!other.contains("WebView2"));
}

fn main() {
    std::hint::black_box(BUILD_ID);
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            updater::cleanup_old_launcher();
            let legacy = Path::new("F:/UserData/larp-launcher");
            let portable = std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(Path::to_owned))
                .filter(|dir| portable_directory(dir));
            let base = if let Some(dir) = portable {
                dir
            } else if use_legacy_directory(legacy, cfg!(debug_assertions)) {
                legacy.to_owned()
            } else {
                app.path().app_config_dir()?
            };
            let webview_data = base.join("webview");
            if let Ok(config) = Config::load(&base) {
                vision::disarm(&config.paths.larp_exe);
            }
            fs::create_dir_all(&webview_data)?;
            app.manage(Launcher {
                base,
                operations: Arc::default(),
                settings_io: Arc::default(),
                runner: process::Runner::default(),
                validator: validator::ValidatorRunner::default(),
            });
            let window = &app.config().app.windows[0];
            let result = tauri::WebviewWindowBuilder::from_config(app, window)?
                .data_directory(webview_data)
                .build();
            #[cfg(windows)]
            if let Err(error) = &result {
                show_window_error(error);
            }
            result?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if !updater::begin_close() {
                    api.prevent_close();
                    return;
                }
                let _ = window.state::<Launcher>().runner.stop();
                let _ = validator::stop_validation(&window.state::<Launcher>().validator);
            }
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap,
            hardware_info,
            check_path,
            save_config,
            load_settings,
            save_settings,
            load_bindings,
            save_bindings,
            reset_bindings,
            start_process,
            stop_process,
            runtime_status,
            install_runtimes,
            import_runtime,
            check_update,
            verify_installation,
            previous_releases,
            install_update,
            open_logs,
            open_cache,
            list_mods,
            check_mods_dir,
            toggle_mod,
            open_mods_folder,
            toggle_vise,
            toggle_vise_item,
            pc_checks,
            pc_fix,
            find_saves,
            import_saves,
            validator_profiles,
            vision_action,
            validator_start,
            validator_stop,
            validator_auto_discover,
            validator_install_presentmon,
            validator_start_capture,
            validator_mark_scene,
            validator_stop_capture,
            validator_generate_template,
            validator_export_bundle,
            validator_compare_images,
            validator_compare_builds,
            validator_list_reports,
            validator_read_text,
            validator_export_report,
            validator_read_image_data_url,
            validator_open_reports_folder,
            validator_inspector_status,
            validator_inspector_arm,
            validator_inspector_command,
            validator_inspector_read_bundle,
        ])
        .run(tauri::generate_context!())
        .expect("Luffy Launcher failed to start");
}

// Preserve existing installations without selecting a developer-specific drive
// on a new player's PC just because a folder happens to exist there.
fn use_legacy_directory(dir: &Path, debug: bool) -> bool {
    dir.join("launcher-config.json").is_file() || (debug && dir.parent().is_some_and(Path::is_dir))
}

#[test]
fn release_only_reuses_an_existing_legacy_configuration() {
    let tmp = tempfile::tempdir().unwrap();
    let old = tmp.path().join("larp-launcher");
    assert!(use_legacy_directory(&old, true));
    assert!(!use_legacy_directory(&old, false));
    fs::create_dir(&old).unwrap();
    assert!(!use_legacy_directory(&old, false));
    fs::write(old.join("launcher-config.json"), b"{}").unwrap();
    assert!(use_legacy_directory(&old, false));
}

fn portable_directory(dir: &Path) -> bool {
    dir.join("launcher-config.json").is_file()
        || dir.join("luffy-portable.txt").is_file()
        || dir.join("vodka-portable.txt").is_file()
}

#[test]
fn portable_mode_accepts_a_marker_or_an_existing_configuration() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    assert!(!portable_directory(dir));
    let marker = dir.join("vodka-portable.txt");
    fs::write(&marker, b"").unwrap();
    assert!(portable_directory(dir));
    assert!(!dir.join("launcher-config.json").exists());
    fs::remove_file(&marker).unwrap();
    fs::create_dir(&marker).unwrap();
    assert!(!portable_directory(dir));
    fs::write(dir.join("launcher-config.json"), b"{}").unwrap();
    assert!(portable_directory(dir));
}
