use std::{
    env, fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::settings::{self, DEFAULT, SETTINGS};

pub const GAME_EXE: &str = "game_scarlett_master.exe";
pub const THEME_TOKENS: &[&str] = &[
    "bg",
    "bg-elevated",
    "surface",
    "surface-hover",
    "border",
    "border-strong",
    "fg",
    "fg-muted",
    "fg-subtle",
    "accent",
    "accent-fg",
    "ok",
    "warn",
    "danger",
];

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Paths {
    pub game_dir: PathBuf,
    pub larp_exe: PathBuf,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub bindings: PathBuf,
    pub shader_replace: PathBuf,
    /// Extra mods folder (`LARP_MODS_DIR`), searched before `mods` beside vodka.exe.
    pub mods_dir: PathBuf,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayStationInput {
    #[default]
    Auto,
    Native,
    Sdl,
}

// Read the old checkbox only when the new selection is absent. A serde
// alias would reject configs containing both keys as a duplicate field.
mod ds_input {
    use super::PlayStationInput;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PlayStationInput, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct SavedInput {
            ds_input: Option<PlayStationInput>,
            #[serde(default)]
            ds_prefer_native: bool,
        }
        let saved = SavedInput::deserialize(deserializer)?;
        Ok(saved.ds_input.unwrap_or(if saved.ds_prefer_native {
            PlayStationInput::Native
        } else {
            PlayStationInput::Auto
        }))
    }

    pub fn serialize<S: Serializer>(mode: &PlayStationInput, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map([("dsInput", mode)])
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LaunchOptions {
    pub console: String,
    pub resolution: String,
    pub skip_intro: bool,
    pub stream_budget: Option<u64>,
    pub card_budget: Option<u64>,
    pub kept_mips_mb: Option<u64>,
    pub ultimate_edition: bool,
    pub vice_city_pack: bool,
    pub dlss_preset: String,
    pub dlss_int8: String,
    pub rt: String,
    pub mip_bias: Option<f32>,
    pub subrender_workers: u8,
    pub lazy_pipelines: bool,
    pub prepare_mode: String,
    pub perf_overlay: bool,
    pub hide_pipeline_banner: bool,
    pub auto_minimize: bool,
    pub game_language: String,
    pub ultrawide: bool,
    pub disable_native_mods: bool,
    pub allow_tearing: bool,
    pub vsync: bool,
    pub async_compute: bool,
    pub weather_fix: bool,
    pub gpu_crash_diagnostics: bool,
    #[serde(flatten, with = "ds_input")]
    pub ds_input: PlayStationInput,
    pub ds_triggers: bool,
    pub ds_trigger_strength: String,
    pub ds_lightbar: String,
    pub ds_haptics: bool,
    pub dstorage_cache_gb: Option<u64>,
    pub use_mfg_unlocker: bool,
    pub mfg_unlocker: PathBuf,
    // Ultrawide & viewport overrides
    pub uw_fov: Option<f32>,
    pub uw_hud_scale: Option<f32>,
    pub uw_borderless: String,
    pub uw_loading_art: String,
    // HDR display tuning
    pub hdr_paper_white: Option<u16>,
    pub hdr_max_nits: Option<u16>,
    // CPU, pipeline & submission tuning
    pub pipeline_workers: Option<u8>,
    pub in_world_pipeline_workers: Option<u8>,
    pub cpu_cores: String,
    pub bg_ecores: String,
    pub driver_bg_threads: String,
    pub driver_cache_trim: String,
    pub defer_lists: String,
    pub thin_threads: Option<u8>,
    pub submit_ahead: String,
    // Ray tracing & shader execution
    pub rt_fast_trace: String,
    pub rt_minimize: String,
    pub rt_positions_mb: Option<u16>,
    pub f16_native: String,
    pub wide_tiles: String,
    pub render_backend: String,
    // Audio & input tuning
    pub audio_async: String,
    pub audio_priority: String,
    pub audio_buffer_ms: Option<u16>,
    pub ds_touchpad: String,
    pub ds_trigger_rumble: String,
    pub haptics_gain_db: Option<i8>,
    pub mouse_raw_thread: String,
    pub hide_pad_cursor: bool,
    // Diagnostics & runtime HUD
    pub log_level: String,
    pub hitch_threshold_ms: Option<u16>,
    pub inspector_hud: bool,
    pub inspector_anomalies: bool,
    // Post-presentation color & calibration (neutral defaults = bypassed)
    pub color_brightness: f32,
    pub color_contrast: f32,
    pub color_saturation: f32,
    pub color_gamma: f32,
    pub color_exposure: f32,
    pub color_temperature: f32,
    pub color_tint: f32,
    pub color_vibrance: f32,
    pub color_black_level: f32,
    pub color_white_level: f32,
    pub color_sharpen: f32,
    pub pipeline_evict_ms: Option<u32>,
}

impl Default for LaunchOptions {
    fn default() -> Self {
        Self {
            console: "series-s".into(),
            resolution: DEFAULT.into(),
            skip_intro: true,
            stream_budget: None,
            card_budget: None,
            kept_mips_mb: None,
            ultimate_edition: false,
            vice_city_pack: false,
            dlss_preset: DEFAULT.into(),
            dlss_int8: "off".into(),
            rt: "hardware".into(),
            mip_bias: None,
            subrender_workers: 8,
            lazy_pipelines: true,
            prepare_mode: "full".into(),
            perf_overlay: false,
            hide_pipeline_banner: false,
            auto_minimize: true,
            game_language: "auto".into(),
            ultrawide: false,
            disable_native_mods: false,
            allow_tearing: true,
            vsync: false,
            async_compute: true,
            weather_fix: false,
            gpu_crash_diagnostics: false,
            ds_input: PlayStationInput::Auto,
            ds_triggers: true,
            ds_trigger_strength: "strong".into(),
            ds_lightbar: "dynamic".into(),
            ds_haptics: true,
            dstorage_cache_gb: None,
            use_mfg_unlocker: true,
            mfg_unlocker: PathBuf::new(),
            uw_fov: None,
            uw_hud_scale: None,
            uw_borderless: DEFAULT.into(),
            uw_loading_art: DEFAULT.into(),
            hdr_paper_white: None,
            hdr_max_nits: None,
            pipeline_workers: None,
            in_world_pipeline_workers: None,
            cpu_cores: DEFAULT.into(),
            bg_ecores: DEFAULT.into(),
            driver_bg_threads: DEFAULT.into(),
            driver_cache_trim: DEFAULT.into(),
            defer_lists: DEFAULT.into(),
            thin_threads: None,
            submit_ahead: DEFAULT.into(),
            rt_fast_trace: DEFAULT.into(),
            rt_minimize: DEFAULT.into(),
            rt_positions_mb: None,
            f16_native: DEFAULT.into(),
            wide_tiles: DEFAULT.into(),
            render_backend: "dx12".into(),
            audio_async: DEFAULT.into(),
            audio_priority: DEFAULT.into(),
            audio_buffer_ms: None,
            ds_touchpad: DEFAULT.into(),
            ds_trigger_rumble: DEFAULT.into(),
            haptics_gain_db: None,
            mouse_raw_thread: DEFAULT.into(),
            hide_pad_cursor: false,
            log_level: "info".into(),
            hitch_threshold_ms: None,
            inspector_hud: false,
            inspector_anomalies: false,
            color_brightness: 0.0,
            color_contrast: 1.0,
            color_saturation: 1.0,
            color_gamma: 1.0,
            color_exposure: 0.0,
            color_temperature: 0.0,
            color_tint: 0.0,
            color_vibrance: 0.0,
            color_black_level: 0.0,
            color_white_level: 1.0,
            color_sharpen: 0.0,
            pipeline_evict_ms: None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Theme {
    pub preset: String,
    pub colors: settings::Values,
    pub brand_title: String,
    pub brand_subtitle: String,
    pub hero_title: String,
    pub logo_mode: String,
    pub custom_logo_path: String,
    pub logo_size: u8,
    pub logo_shape: String,
    pub hero_image_mode: String,
    pub custom_hero_path: String,
    pub hero_height: String,
    pub hero_dim: u8,
    pub corner_style: String,
    pub density: String,
    pub rail_width: u16,
    pub sidebar_glow: bool,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            preset: "ember".into(),
            colors: Default::default(),
            brand_title: "Luffy".into(),
            brand_subtitle: "by Nimbu".into(),
            hero_title: "Luffy".into(),
            logo_mode: "default".into(),
            custom_logo_path: String::new(),
            logo_size: 34,
            logo_shape: "rounded".into(),
            hero_image_mode: "default".into(),
            custom_hero_path: String::new(),
            hero_height: "normal".into(),
            hero_dim: 55,
            corner_style: "soft".into(),
            density: "normal".into(),
            rail_width: 204,
            sidebar_glow: true,
        }
    }
}

/// Use the Windows display language, which may differ from the regional format.
pub fn system_language() -> Option<String> {
    #[cfg(windows)]
    {
        use windows::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
        let mut name = [0u16; 85];
        // SAFETY: the default sort ID is zero. The binding supplies the buffer length.
        let n = unsafe { LCIDToLocaleName(u32::from(GetUserDefaultUILanguage()), Some(&mut name), 0) };
        if n > 1 {
            return String::from_utf16(&name[..n as usize - 1]).ok();
        }
    }
    None
}

fn default_language() -> String {
    "auto".into()
}

pub const SUPPORTED_LANGUAGES: &[&str] = &[
    "auto", "ar", "en", "zh-CN", "zh-TW", "es", "pt-BR", "fr", "de", "ru", "it", "pl", "tr", "ko",
];

pub const SUPPORTED_GAME_LANGUAGES: &[&str] = &[
    "auto", "en-US", "fr-FR", "de-DE", "it-IT", "es-ES", "es-MX", "pt-BR", "pt-PT", "ru-RU",
    "pl-PL", "ko-KR", "zh-CN", "zh-TW",
];

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SavedProfile {
    pub id: String,
    pub name: String,
    pub description: String,
    pub launch: LaunchOptions,
    pub settings: settings::Values,
}

impl Default for SavedProfile {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            description: String::new(),
            launch: LaunchOptions::default(),
            settings: settings::Values::default(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UpdatePreferences {
    pub channel: String,
    pub auto_check: bool,
    pub interval_hours: u16,
    pub custom_manifest_url: String,
}

impl Default for UpdatePreferences {
    fn default() -> Self {
        Self {
            channel: "stable".into(),
            auto_check: true,
            interval_hours: 6,
            custom_manifest_url: String::new(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Config {
    #[serde(rename = "configVersion", default)]
    pub config_version: u32,
    pub paths: Paths,
    pub launch: LaunchOptions,
    pub theme: Theme,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(rename = "savedProfiles", default)]
    pub saved_profiles: Vec<SavedProfile>,
    #[serde(default)]
    pub update: UpdatePreferences,
}

pub const CURRENT_CONFIG_VERSION: u32 = 1;

impl Default for Config {
    fn default() -> Self {
        Self {
            config_version: CURRENT_CONFIG_VERSION,
            paths: Paths::default(),
            launch: LaunchOptions::default(),
            theme: Theme::default(),
            language: default_language(),
            saved_profiles: Vec::new(),
            update: UpdatePreferences::default(),
        }
    }
}

impl Config {
    pub fn initial(base: &Path) -> Self {
        let from_env = |key| {
            env::var_os(key)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let cwd = env::current_dir().ok();
        let launcher = env::current_exe().ok();
        let beside = launcher.as_deref().and_then(Path::parent);
        let game_dir = from_env("LARP_GAME_DIR")
            .or_else(|| {
                [cwd.as_deref(), beside, beside.and_then(Path::parent)]
                    .into_iter()
                    .flatten()
                    .find(|dir| dir.join(GAME_EXE).is_file())
                    .map(Path::to_owned)
            })
            .unwrap_or_default();
        let larp_exe = [beside, cwd.as_deref(), Some(game_dir.as_path())]
            .into_iter()
            .flatten()
            .filter(|dir| !dir.as_os_str().is_empty())
            .flat_map(|dir| {
                [
                    dir.join("Luffy.exe"),
                    dir.join("bin").join("Luffy.exe"),
                    dir.join("vodka.exe"),
                    dir.join("bin").join("vodka.exe"),
                    dir.join("larp.exe"),
                    dir.join("bin").join("larp.exe"),
                ]
            })
            .find(|file| file.is_file())
            .unwrap_or_default();
        let bindings = from_env("LARP_MNK_BINDINGS").unwrap_or_else(|| {
            let file = game_dir.join("bindings.ini");
            if file.is_absolute() && file.is_file() {
                file
            } else {
                PathBuf::new()
            }
        });
        let data_dir = from_env("LARP_DATA_DIR")
            .or_else(|| existing_subdir(&game_dir, "data"))
            .or_else(|| beside.and_then(|dir| existing_subdir(dir, "data")))
            .unwrap_or_else(|| base.join("data"));
        // A portable install keeps its cache beside the launcher (#709).
        let cache_dir = from_env("LARP_CACHE_DIR")
            .or_else(|| beside.and_then(|dir| existing_subdir(dir, "cache")))
            .unwrap_or_else(|| base.join("cache"));
        Self {
            paths: Paths {
                game_dir,
                larp_exe,
                data_dir,
                bindings,
                cache_dir,
                shader_replace: from_env("LARP_SHADER_REPLACE").unwrap_or_default(),
                mods_dir: PathBuf::new(),
            },
            ..Self::default()
        }
    }

    pub fn load(base: &Path) -> Result<Self> {
        let path = base.join("launcher-config.json");
        match fs::read(&path) {
            Ok(bytes) => {
                // serde_json rejects a UTF-8 byte order mark, which Windows editors add.
                let json = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
                let mut config: Self = serde_json::from_slice(json)
                    .with_context(|| format!("Reading {}", path.display()))?;
                let beside = env::current_exe()
                    .ok()
                    .and_then(|exe| exe.parent().map(Path::to_owned));
                let mut dirty = migrate_core_exe(&mut config.paths, beside.as_deref());
                // Migrate legacy pre-progressive configs (configVersion == 0) once so existing installs
                // do not block 50+ minutes compiling 100k unused manifest permutations on startup.
                if config.config_version < CURRENT_CONFIG_VERSION {
                    if config.config_version == 0 && !config.launch.lazy_pipelines {
                        config.launch.lazy_pipelines = true;
                    }
                    config.config_version = CURRENT_CONFIG_VERSION;
                    dirty = true;
                }
                let clamped = config.launch.subrender_workers.clamp(5, 8);
                if clamped != config.launch.subrender_workers {
                    config.launch.subrender_workers = clamped;
                    dirty = true;
                }
                if config.launch.rt != "hardware" {
                    config.launch.rt = "hardware".into();
                    dirty = true;
                }
                if !SUPPORTED_LANGUAGES.contains(&config.language.as_str()) {
                    config.language = default_language();
                    dirty = true;
                }
                if !SUPPORTED_GAME_LANGUAGES.contains(&config.launch.game_language.as_str()) {
                    config.launch.game_language = "auto".into();
                    dirty = true;
                }
                if dirty {
                    let _ = config.save(base);
                }
                Ok(config)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::initial(base)),
            Err(error) => Err(error).with_context(|| format!("Opening {}", path.display())),
        }
    }

    pub fn save(&self, base: &Path) -> Result<()> {
        self.validate()?;
        let mut bytes = serde_json::to_vec_pretty(self)?;
        bytes.push(b'\n');
        settings::atomic_write(&base.join("launcher-config.json"), &bytes)
    }

    pub fn validate(&self) -> Result<()> {
        let options = &self.launch;
        ensure!(
            matches!(options.console.as_str(), "series-x" | "series-s"),
            "Choose a console"
        );
        ensure!(
            options.resolution == DEFAULT
                || SETTINGS.iter().any(|def| {
                    def.key == "resolution"
                        && def
                            .choices
                            .iter()
                            .any(|choice| choice.text == options.resolution)
                }),
            "Choose a supported resolution"
        );
        ensure!(
            matches!(
                options.dlss_preset.as_str(),
                "default" | "M" | "L" | "K" | "J" | "E" | "D" | "C" | "B" | "A"
            ),
            "Choose a supported DLSS preset"
        );
        ensure!(
            matches!(
                options.dlss_int8.as_str(),
                "off"
                    | "auto-precision"
                    | "auto-performance"
                    | "m-int8"
                    | "m-perf"
                    | "l-int8"
                    | "l-perf"
            ),
            "Choose a supported DLSS INT8 mode"
        );
        ensure!(
            matches!(options.rt.as_str(), "hardware" | "off"),
            "Choose a ray tracing mode"
        );
        ensure!(
            SUPPORTED_LANGUAGES.contains(&self.language.as_str()),
            "Choose a supported launcher language"
        );
        ensure!(
            SUPPORTED_GAME_LANGUAGES.contains(&options.game_language.as_str()),
            "Choose a supported game language"
        );
        ensure!(
            options.mip_bias.is_none_or(f32::is_finite),
            "Mip bias must be a finite number"
        );
        ensure!(
            matches!(options.prepare_mode.as_str(), "full" | "balanced" | "fast"),
            "Choose a supported shader preparation mode"
        );
        ensure!(
            (5..=8).contains(&options.subrender_workers),
            "Subrender workers must be between 5 and 8"
        );
        for (label, value) in [
            ("Stream budget", options.stream_budget),
            ("Card budget", options.card_budget),
        ] {
            ensure!(
                value.is_none_or(|amount| (1..=(u64::MAX >> 20)).contains(&amount)),
                "{label} must be a positive number of MB"
            );
        }
        ensure!(
            options
                .dstorage_cache_gb
                .is_none_or(|amount| amount <= (u64::MAX >> 30)),
            "DirectStorage cache cap is too large"
        );
        ensure!(
            matches!(
                self.theme.preset.as_str(),
                "ember" | "obsidian" | "paper" | "zinc" | "chalk"
            ),
            "Unknown theme"
        );
        for (key, value) in &self.theme.colors {
            let digits = value.strip_prefix('#').unwrap_or("");
            ensure!(
                THEME_TOKENS.contains(&key.as_str())
                    && digits.len() == 6
                    && digits.bytes().all(|digit| digit.is_ascii_hexdigit()),
                "Invalid theme color {key}"
            );
        }
        ensure!(
            self.theme.brand_title.chars().count() <= 48,
            "Brand title must be 48 characters or fewer"
        );
        ensure!(
            self.theme.brand_subtitle.chars().count() <= 48,
            "Brand subtitle must be 48 characters or fewer"
        );
        ensure!(
            self.theme.hero_title.chars().count() <= 64,
            "Hero title must be 64 characters or fewer"
        );
        ensure!(
            matches!(self.theme.logo_mode.as_str(), "default" | "monogram" | "custom" | "hidden"),
            "Choose a supported logo mode"
        );
        ensure!(
            (20..=56).contains(&self.theme.logo_size),
            "Logo size must be between 20 and 56 pixels"
        );
        ensure!(
            matches!(self.theme.logo_shape.as_str(), "rounded" | "circle" | "square"),
            "Choose a supported logo shape"
        );
        ensure!(
            matches!(self.theme.hero_image_mode.as_str(), "default" | "custom" | "gradient"),
            "Choose a supported hero image mode"
        );
        ensure!(
            matches!(self.theme.hero_height.as_str(), "compact" | "normal" | "tall" | "hidden"),
            "Choose a supported hero banner height"
        );
        ensure!(
            self.theme.hero_dim <= 90,
            "Hero vignette opacity must be between 0 and 90%"
        );
        ensure!(
            matches!(self.theme.corner_style.as_str(), "sharp" | "soft" | "round"),
            "Choose a supported corner style"
        );
        ensure!(
            matches!(self.theme.density.as_str(), "compact" | "normal" | "spacious"),
            "Choose a supported UI density"
        );
        ensure!(
            (176..=268).contains(&self.theme.rail_width),
            "Sidebar width must be between 176 and 268 pixels"
        );
        ensure!(
            self.theme.custom_logo_path.chars().count() <= 512
                && self.theme.custom_hero_path.chars().count() <= 512,
            "Custom image path is too long"
        );
        ensure!(
            options.uw_fov.is_none_or(|v| v.is_finite() && (0.5..=2.0).contains(&v)),
            "FOV multiplier must be between 0.5 and 2.0"
        );
        ensure!(
            options.uw_hud_scale.is_none_or(|v| v.is_finite() && (0.8..=2.0).contains(&v)),
            "HUD scale must be between 0.8 and 2.0"
        );
        ensure!(
            matches!(options.uw_borderless.as_str(), "default" | "off" | "fit" | "stretch"),
            "Choose a supported ultrawide borderless mode"
        );
        ensure!(
            matches!(options.uw_loading_art.as_str(), "default" | "fit" | "fill"),
            "Choose a supported loading screen framing mode"
        );
        ensure!(
            options.hdr_paper_white.is_none_or(|v| (80..=500).contains(&v)),
            "HDR paper white must be between 80 and 500 nits"
        );
        ensure!(
            options.hdr_max_nits.is_none_or(|v| (200..=10000).contains(&v)),
            "HDR peak luminance must be between 200 and 10000 nits"
        );
        ensure!(
            options.pipeline_workers.is_none_or(|v| (1..=64).contains(&v)),
            "Shader preparation workers must be between 1 and 64"
        );
        ensure!(
            options.in_world_pipeline_workers.is_none_or(|v| (1..=32).contains(&v)),
            "In-world pipeline workers must be between 1 and 32"
        );
        ensure!(
            matches!(options.cpu_cores.as_str(), "default" | "fast" | "title" | "free"),
            "Choose a supported CPU core affinity mode"
        );
        ensure!(
            matches!(options.bg_ecores.as_str(), "default" | "1" | "0"),
            "Choose a supported E-core offload mode"
        );
        ensure!(
            matches!(options.driver_bg_threads.as_str(), "default" | "low" | "off"),
            "Choose a supported NVIDIA driver background thread policy"
        );
        ensure!(
            matches!(options.driver_cache_trim.as_str(), "default" | "1" | "report" | "0"),
            "Choose a supported NVIDIA cache trim mode"
        );
        ensure!(
            matches!(options.defer_lists.as_str(), "default" | "1" | "auto" | "0"),
            "Choose a supported deferred command list mode"
        );
        ensure!(
            options.thin_threads.is_none_or(|v| (1..=32).contains(&v)),
            "Deferred list translator threads must be between 1 and 32"
        );
        ensure!(
            matches!(options.submit_ahead.as_str(), "default" | "1" | "0"),
            "Choose a supported submit-ahead mode"
        );
        ensure!(
            matches!(options.rt_fast_trace.as_str(), "default" | "tlas" | "all" | "0"),
            "Choose a supported RT BVH build priority"
        );
        ensure!(
            matches!(options.rt_minimize.as_str(), "default" | "auto" | "on" | "off"),
            "Choose a supported RT memory compaction mode"
        );
        ensure!(
            options.rt_positions_mb.is_none_or(|v| (64..=4095).contains(&v)),
            "RT vertex positions pool must be between 64 and 4095 MB"
        );
        ensure!(
            matches!(options.f16_native.as_str(), "default" | "1" | "0"),
            "Choose a supported FP16 translation mode"
        );
        ensure!(
            matches!(options.wide_tiles.as_str(), "default" | "1" | "0"),
            "Choose a supported wave tiling mode"
        );
        ensure!(
            matches!(options.render_backend.as_str(), "dx12" | "vulkan"),
            "Choose DirectX 12 or Vulkan"
        );
        ensure!(
            matches!(options.audio_async.as_str(), "default" | "1" | "0"),
            "Choose a supported async audio DSP mode"
        );
        ensure!(
            matches!(options.audio_priority.as_str(), "default" | "1" | "0"),
            "Choose a supported audio priority mode"
        );
        ensure!(
            options.audio_buffer_ms.is_none_or(|v| (60..=500).contains(&v)),
            "Audio lead buffer must be between 60 and 500 ms"
        );
        ensure!(
            matches!(options.ds_touchpad.as_str(), "default" | "full" | "map" | "split" | "off"),
            "Choose a supported DualSense touchpad mode"
        );
        ensure!(
            matches!(options.ds_trigger_rumble.as_str(), "default" | "off" | "wall"),
            "Choose a supported adaptive trigger feel mode"
        );
        ensure!(
            options.haptics_gain_db.is_none_or(|v| (-24..=24).contains(&v)),
            "DualSense haptics gain must be between -24 and +24 dB"
        );
        ensure!(
            matches!(options.mouse_raw_thread.as_str(), "default" | "1" | "0"),
            "Choose a supported raw mouse thread mode"
        );
        ensure!(
            matches!(options.log_level.as_str(), "info" | "debug" | "warn"),
            "Choose a supported runtime log level"
        );
        ensure!(
            options.hitch_threshold_ms.is_none_or(|v| v <= 2000),
            "Hitch diagnostic threshold must be 2000 ms or less"
        );
        for (label, value, min, max) in [
            ("Brightness", options.color_brightness, -0.5, 0.5),
            ("Contrast", options.color_contrast, 0.5, 1.5),
            ("Saturation", options.color_saturation, 0.0, 2.0),
            ("Display gamma", options.color_gamma, 0.5, 2.0),
            ("Exposure", options.color_exposure, -2.0, 2.0),
            ("Color temperature", options.color_temperature, -1.0, 1.0),
            ("Color tint", options.color_tint, -1.0, 1.0),
            ("Vibrance", options.color_vibrance, -1.0, 1.0),
            ("Black level", options.color_black_level, -0.1, 0.1),
            ("White level", options.color_white_level, 0.8, 1.2),
            ("Post sharpening", options.color_sharpen, 0.0, 1.0),
        ] {
            ensure!(
                value.is_finite() && (min..=max).contains(&value),
                "{label} must be between {min} and {max}"
            );
        }
        ensure!(
            options.pipeline_evict_ms.is_none_or(|v| v == 0 || (5_000..=3_600_000).contains(&v)),
            "Pipeline eviction idle time must be 0 (off) or between 5000 and 3600000 ms"
        );
        ensure!(
            matches!(self.update.channel.as_str(), "stable" | "rc" | "dev"),
            "Choose a supported update channel"
        );
        ensure!(
            (1..=168).contains(&self.update.interval_hours),
            "Update interval must be between 1 and 168 hours"
        );
        ensure!(
            self.update.custom_manifest_url.is_empty()
                || self.update.custom_manifest_url.starts_with("https://"),
            "Custom update manifest URL must use HTTPS"
        );
        ensure!(
            self.saved_profiles.len() <= 64,
            "At most 64 saved custom profiles are supported"
        );
        for profile in &self.saved_profiles {
            ensure!(
                !profile.id.trim().is_empty() && !profile.name.trim().is_empty(),
                "Saved custom profile must have a name"
            );
        }
        Ok(())
    }
}

pub fn absolute(path: &Path) -> Result<PathBuf> {
    ensure!(path.is_absolute(), "Choose an absolute path");
    // Keep the user-facing Windows path syntax for arguments and environment variables.
    Ok(path.to_owned())
}

fn is_in_source_tree(path: &Path) -> bool {
    path.ancestors().any(|dir| dir.join(".larp-root").is_file())
}

pub fn writable_dir(path: &Path) -> Result<PathBuf> {
    let path = absolute(path)?;
    let parent = path
        .ancestors()
        .find(|dir| dir.exists())
        .context("This drive does not exist")?;
    let resolved = parent.canonicalize()?;
    ensure!(resolved.is_dir(), "{} is a file", parent.display());
    ensure!(
        !is_in_source_tree(&resolved),
        "Choose a folder outside the LARP source tree"
    );
    Ok(path)
}

/// `<dir>/<name>` when `dir` is absolute and already holds that folder:
/// the `data` and `cache` folders of a packaged or portable install.
fn existing_subdir(dir: &Path, name: &str) -> Option<PathBuf> {
    let sub = dir.join(name);
    (sub.is_absolute() && sub.is_dir()).then_some(sub)
}

pub fn data_dir(path: &Path) -> Result<PathBuf> {
    let dir = writable_dir(path)?;
    writable_dir(&dir.join("7952987A"))?;
    Ok(dir)
}

pub fn is_launcher_exe(path: &Path) -> bool {
    let by_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| {
            n.eq_ignore_ascii_case("vodka-launcher.exe")
                || n.eq_ignore_ascii_case("larp-launcher.exe")
                || n.eq_ignore_ascii_case("Luffy.Launcher.exe")
        });
    if by_name {
        return true;
    }
    if let (Ok(given), Ok(current)) = (path.canonicalize(), std::env::current_exe().and_then(|p| p.canonicalize())) {
        return given == current;
    }
    false
}

pub fn validate_path(key: &str, path: &Path) -> Result<()> {
    match key {
        "gameDir" => {
            ensure!(
                absolute(path)?.join(GAME_EXE).is_file(),
                "Select the folder containing {GAME_EXE}"
            );
        }
        "larpExe" => {
            ensure!(
                absolute(path)?.is_file()
                    && path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe")),
                "Select the Luffy executable (Luffy.exe)"
            );
            ensure!(
                !is_launcher_exe(path),
                "That is the launcher itself (Luffy.Launcher.exe). Select Luffy.exe instead."
            );
        }
        "dataDir" => {
            data_dir(path)?;
        }
        "cacheDir" => {
            writable_dir(path)?;
        }
        "modsDir" => {
            ensure!(
                path.as_os_str().is_empty() || absolute(path)?.is_dir(),
                "Select a mods folder"
            );
        }
        "shaderReplace" => {
            ensure!(
                path.as_os_str().is_empty() || absolute(path)?.is_dir(),
                "Select a shader replacement folder"
            );
        }
        "bindings" | "mfgUnlocker" => {
            let ext = if key == "bindings" { "ini" } else { "dll" };
            ensure!(
                path.as_os_str().is_empty()
                    || (absolute(path)?.is_file()
                        && path
                            .extension()
                            .is_some_and(|given| given.eq_ignore_ascii_case(ext))),
                "Select an existing .{ext} file"
            );
        }
        _ => anyhow::bail!("Unknown path field"),
    }
    Ok(())
}

pub fn migrate_core_exe(paths: &mut Paths, beside: Option<&Path>) -> bool {
    let is_legacy_name = paths
        .larp_exe
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("larp.exe") || n.eq_ignore_ascii_case("vodka.exe"));
    if is_legacy_name
        && let Some(parent) = paths.larp_exe.parent()
    {
        for name in ["Luffy.exe", "vodka.exe"] {
            let sibling = parent.join(name);
            if sibling != paths.larp_exe && sibling.is_file() {
                paths.larp_exe = sibling;
                return true;
            }
        }
    }
    if (paths.larp_exe.as_os_str().is_empty() || !paths.larp_exe.is_file())
        && let Some(dir) = beside
    {
        for name in ["Luffy.exe", "vodka.exe"] {
            let beside_core = dir.join(name);
            if beside_core.is_file() {
                paths.larp_exe = beside_core;
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playstation_input_migrates_the_checkbox_and_round_trips_one_choice() {
        use PlayStationInput::{Auto, Native, Sdl};
        for (json, expected) in [
            (r#"{}"#, Auto),
            (r#"{"launch":{}}"#, Auto),
            (r#"{"launch":{"dsPreferNative":false}}"#, Auto),
            (r#"{"launch":{"dsPreferNative":true}}"#, Native),
            (r#"{"launch":{"dsPreferNative":true,"dsInput":"sdl"}}"#, Sdl),
            (r#"{"launch":{"dsInput":"auto","dsPreferNative":true}}"#, Auto),
        ] {
            let config: Config = serde_json::from_str(json).unwrap();
            assert_eq!(config.launch.ds_input, expected);
        }
        let mut config = Config::default();
        config.launch.ds_triggers = false;
        config.launch.ds_haptics = false;
        config.launch.ds_trigger_strength = "weak".into();
        config.launch.ds_lightbar = "amber".into();
        for (mode, value) in [(Native, "native"), (Sdl, "sdl"), (Auto, "auto")] {
            config.launch.ds_input = mode;
            config.validate().unwrap();
            let saved = serde_json::to_value(&config).unwrap();
            assert_eq!(saved["launch"]["dsInput"], value);
            assert!(saved["launch"].get("dsPreferNative").is_none());
            assert_eq!(serde_json::from_value::<Config>(saved).unwrap(), config);
        }
    }

    #[test]
    fn old_configs_keep_full_preparation_and_modes_round_trip() {
        let mut config: Config = serde_json::from_str(r#"{"launch": {"lazyPipelines": true}}"#).unwrap();
        assert_eq!(config.launch.prepare_mode, "full");
        for mode in ["fast", "balanced", "full"] {
            config.launch.prepare_mode = mode.into();
            config.validate().unwrap();
            let saved = serde_json::to_value(&config).unwrap();
            assert_eq!(saved["launch"]["prepareMode"], mode);
            let restored = serde_json::from_value::<Config>(saved).unwrap();
            assert_eq!(restored.launch.prepare_mode, mode);
            assert!(restored.launch.lazy_pipelines);
        }
        config.launch.prepare_mode = "unsupported".into();
        assert!(config.validate().is_err());
    }

    #[test]
    fn dlss_int8_defaults_to_off_and_validates_modes() {
        let mut config: Config =
            serde_json::from_str(r#"{"launch": {"dlssPreset": "K"}}"#).unwrap();
        assert_eq!(config.launch.dlss_int8, "off");
        for mode in [
            "off",
            "auto-precision",
            "auto-performance",
            "m-int8",
            "m-perf",
            "l-int8",
            "l-perf",
        ] {
            config.launch.dlss_int8 = mode.into();
            config.validate().unwrap();
        }
        config.launch.dlss_int8 = "unsupported".into();
        assert_eq!(
            config.validate().unwrap_err().to_string(),
            "Choose a supported DLSS INT8 mode"
        );
    }

    #[test]
    fn launcher_language_follows_windows_unless_explicitly_chosen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("launcher-config.json");
        for (json, expected) in [
            ("{}", "auto"),
            (r#"{"language":"en"}"#, "en"),
            (r#"{"language":"ar"}"#, "ar"),
            (r#"{"language":"unknown"}"#, "auto"),
        ] {
            fs::write(&path, json).unwrap();
            let config = Config::load(dir.path()).unwrap();
            assert_eq!(config.language, expected);
            assert_eq!(config.launch.game_language, "auto");
            config.validate().unwrap();
        }
    }

    #[test]
    fn loads_a_config_saved_with_a_utf8_bom() {
        // Windows PowerShell and older Notepad write UTF-8 with a byte order mark.
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("launcher-config.json"),
            "\u{feff}{\"language\":\"de\",\"launch\":{\"console\":\"series-x\"}}",
        )
        .unwrap();
        let loaded = Config::load(dir.path()).unwrap();
        assert_eq!(loaded.language, "de");
        assert_eq!(loaded.launch.console, "series-x");
    }

    #[test]
    fn migrates_legacy_rt_off_to_hardware() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("launcher-config.json"),
            r#"{"launch": {"rt": "off"}}"#,
        )
        .unwrap();
        let loaded = Config::load(dir.path()).unwrap();
        assert_eq!(loaded.launch.rt, "hardware");
    }

    #[test]
    fn migrates_legacy_larp_exe_to_vodka_exe() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("larp.exe");
        let vodka = dir.path().join("vodka.exe");
        fs::write(&legacy, b"old").unwrap();
        fs::write(&vodka, b"new").unwrap();
        let mut paths = Paths {
            larp_exe: legacy,
            ..Paths::default()
        };
        assert!(migrate_core_exe(&mut paths, None));
        assert_eq!(paths.larp_exe, vodka);
    }

    #[test]
    fn config_round_trips_paths_launch_and_palette() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = Config::initial(dir.path());
        config.launch.resolution = "2560x1440".into();
        config.launch.card_budget = Some(6144);
        config.launch.uw_fov = Some(1.15);
        config.launch.pipeline_workers = Some(8);
        config.launch.cpu_cores = "fast".into();
        config.launch.rt_minimize = "on".into();
        config.launch.audio_buffer_ms = Some(90);
        config.launch.haptics_gain_db = Some(-6);
        config.launch.inspector_hud = true;
        config.theme.preset = "paper".into();
        config.theme.brand_title = "CustomBrand".into();
        config.theme.hero_title = "Custom Hero".into();
        config.theme.logo_mode = "monogram".into();
        config.theme.corner_style = "round".into();
        config.theme.rail_width = 230;
        config
            .theme
            .colors
            .insert("accent".into(), "#333333".into());
        config.save(dir.path()).unwrap();
        assert_eq!(Config::load(dir.path()).unwrap(), config);
        config
            .theme
            .colors
            .insert("accent".into(), "#xyzxyz".into());
        assert!(config.save(dir.path()).is_err());
        assert_eq!(
            Config::load(dir.path()).unwrap().theme.colors["accent"],
            "#333333"
        );
    }

    #[test]
    fn existing_subdir_finds_portable_folders_only_when_present() {
        let install = tempfile::tempdir().unwrap();
        fs::create_dir(install.path().join("cache")).unwrap();
        fs::write(install.path().join("data"), b"").unwrap();

        assert_eq!(
            existing_subdir(install.path(), "cache"),
            Some(install.path().join("cache"))
        );
        assert_eq!(
            existing_subdir(install.path(), "data"),
            None,
            "a file is not a folder"
        );
        assert_eq!(existing_subdir(install.path(), "missing"), None);
        assert_eq!(
            existing_subdir(Path::new(""), "src"),
            None,
            "an unset directory never resolves against the working directory"
        );
    }

    #[test]
    fn migrates_v0_lazy_pipelines_false_to_true_and_keeps_v1_choice() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("launcher-config.json"),
            r#"{"launch": {"lazyPipelines": false}}"#,
        )
        .unwrap();
        let migrated = Config::load(dir.path()).unwrap();
        assert_eq!(migrated.config_version, CURRENT_CONFIG_VERSION);
        assert!(migrated.launch.lazy_pipelines);

        fs::write(
            dir.path().join("launcher-config.json"),
            format!(
                r#"{{"configVersion": {}, "launch": {{"lazyPipelines": false}}}}"#,
                CURRENT_CONFIG_VERSION
            ),
        )
        .unwrap();
        let explicit = Config::load(dir.path()).unwrap();
        assert_eq!(explicit.config_version, CURRENT_CONFIG_VERSION);
        assert!(!explicit.launch.lazy_pipelines);
    }
}
