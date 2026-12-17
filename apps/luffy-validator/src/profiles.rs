use std::path::Path;

use anyhow::Result;

use crate::json::Json;
use crate::model::{ObservedField, Provenance, ReferenceProfile};

fn f(key: &str, label: &str, value: &str, provenance: Provenance, source: &str) -> ObservedField {
    ObservedField {
        key: key.to_owned(),
        label: label.to_owned(),
        value: value.to_owned(),
        provenance,
        source: source.to_owned(),
    }
}

/// Builds the 4 profiles with strict epistemic separation:
/// - `VerifiedConsoleMeasurement` (`verified_console_measurement`): ONLY from imported, genuine console captures/measurements.
/// - `LuffyRuntimeSetting` (`luffy_runtime_setting`): Luffy source code defaults / configuration settings (NEVER labeled console truth!).
/// - `Inferred` (`inferred`): reasoned estimates clearly marked as inferred.
/// - `Unknown` (`unknown`): unmeasured retail Xbox console internals until populated via user-supplied reference JSON.
pub fn build_profiles(custom_override_path: Option<&Path>) -> Result<Vec<ReferenceProfile>> {
    use Provenance::{Inferred, LuffyRuntimeSetting, Unknown};

    let series_s = ReferenceProfile {
        id: "series-s-ref".into(),
        name: "Xbox Series S Reference".into(),
        description: "Baseline Series S target sheet. Internal retail Xbox parameters stay Unknown until imported from genuine console captures; Luffy source settings are separated cleanly as LuffyRuntimeSetting.".into(),
        fields: vec![
            f("output_resolution", "Output Resolution", "1920x1080 (Luffy config target; console signal uncaptured)", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs (default Series S output target)"),
            f("internal_resolution", "Actual Internal Resolution", "Unknown on retail console (Luffy notes 1280x720 TAAU at 1080p)", Unknown, "Requires genuine Series S pixel/depth edge capture"),
            f("dynamic_resolution", "Dynamic Resolution", "Unknown on retail console", Unknown, "Not measurable from static Luffy source"),
            f("temporal_reconstruction", "Temporal Reconstruction", "Title built-in TAAU (observed when upscaler=off in Luffy)", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs"),
            f("texture_quality", "Texture Quality", "Unknown retail console mip tier", Unknown, "Requires console VRAM/capture verification"),
            f("texture_streaming_budget", "Texture Streaming Budget", "7,776 MiB standard memory limit configured in Luffy guest title_memory()", LuffyRuntimeSetting, "crates/larp-gpu/src/console.rs:title_memory(SeriesS)"),
            f("geometry_lod", "Geometry LOD", "Unknown retail console preset (Luffy default scale=100%)", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs"),
            f("shadow_resolution", "Shadow Resolution", "Unknown retail console cascade resolution", Unknown, "Requires retail Series S capture"),
            f("reflection_resolution", "Reflection Resolution", "Unknown retail console RT/SSR resolution", Unknown, "Requires retail Series S capture"),
            f("ray_tracing", "Ray-Tracing Configuration", "BVH / inline RayQuery shaders present in guest image (console ray counts unknown)", Inferred, "Guest shader hashes in crates/larp-gpu/src/bvh.rs"),
            f("volumetric_lighting", "Volumetric Lighting", "Unknown", Unknown, "Requires retail Series S capture"),
            f("ambient_occlusion", "Ambient Occlusion", "Unknown", Unknown, "Requires retail Series S capture"),
            f("crowd_traffic_density", "Crowd & Traffic Density", "Unknown retail console density (Luffy default multiplier=100%)", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs"),
            f("draw_distance", "Draw Distance", "Unknown retail console distance (Luffy default multiplier=100%)", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs"),
            f("frame_rate_target", "Frame-Rate Target", "30 FPS config target in Luffy (retail frame pacing requires console capture)", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs & console runtime target"),
        ],
    };

    let series_x = ReferenceProfile {
        id: "series-x-ref".into(),
        name: "Xbox Series X Reference".into(),
        description: "Baseline Series X target sheet. Internal retail Xbox parameters stay Unknown until imported from genuine console captures.".into(),
        fields: vec![
            f("output_resolution", "Output Resolution", "3840x2160 (Luffy config target; console signal uncaptured)", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs"),
            f("internal_resolution", "Actual Internal Resolution", "Unknown DRS range on retail Series X", Unknown, "Requires genuine Series X capture"),
            f("dynamic_resolution", "Dynamic Resolution", "Unknown on retail console", Unknown, "Not measurable from static Luffy source"),
            f("temporal_reconstruction", "Temporal Reconstruction", "Title built-in TAAU (observed in Luffy)", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs"),
            f("texture_quality", "Texture Quality", "Unknown retail console mip tier", Unknown, "Requires retail Series X capture"),
            f("texture_streaming_budget", "Texture Streaming Budget", "10,240 MiB GPU-optimal + 3,584 MiB standard configured in Luffy guest title_memory()", LuffyRuntimeSetting, "crates/larp-gpu/src/console.rs:title_memory(SeriesX)"),
            f("geometry_lod", "Geometry LOD", "Unknown retail console preset (Luffy default=100%)", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs"),
            f("shadow_resolution", "Shadow Resolution", "Unknown", Unknown, "Requires retail Series X capture"),
            f("reflection_resolution", "Reflection Resolution", "Unknown", Unknown, "Requires retail Series X capture"),
            f("ray_tracing", "Ray-Tracing Configuration", "BVH / inline RayQuery shaders present in guest image (console ray counts unknown)", Inferred, "Guest shader hashes in crates/larp-gpu/src/bvh.rs"),
            f("volumetric_lighting", "Volumetric Lighting", "Unknown", Unknown, "Requires retail Series X capture"),
            f("ambient_occlusion", "Ambient Occlusion", "Unknown", Unknown, "Requires retail Series X capture"),
            f("crowd_traffic_density", "Crowd & Traffic Density", "Unknown retail console density (Luffy default=100%)", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs"),
            f("draw_distance", "Draw Distance", "Unknown retail console distance (Luffy default=100%)", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs"),
            f("frame_rate_target", "Frame-Rate Target", "30 FPS config target in Luffy (retail console modes require capture)", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs"),
        ],
    };

    let luffy_accuracy = ReferenceProfile {
        id: "luffy-accuracy".into(),
        name: "Luffy Native Accuracy".into(),
        description: "Xbox Accuracy defaults enforced by apps/larp on RTX 5060 8 GB Windows x64 (Luffy runtime settings).".into(),
        fields: vec![
            f("output_resolution", "Output Resolution", "1920x1080 (Series S profile default)", LuffyRuntimeSetting, "apps/larp/src/main.rs:show_config & settings.rs"),
            f("internal_resolution", "Actual Internal Resolution", "1280x720 (Title TAAU 2/3) or Native 1920x1080 in dev test", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs"),
            f("dynamic_resolution", "Dynamic Resolution", "Follows title scaling_mode when upscaler=off", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs"),
            f("temporal_reconstruction", "Temporal Reconstruction", "off (Title built-in TAAU preserved; no forced DLSS)", LuffyRuntimeSetting, "apps/larp/src/main.rs:show_config"),
            f("texture_quality", "Texture Quality", "full (0 mip drop enforced in Accuracy mode)", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs:texture_detail=full"),
            f("texture_streaming_budget", "Texture Streaming Budget", "Live DXGI budget minus CardMem safety margin", LuffyRuntimeSetting, "crates/larp-gpu/src/cardmem.rs"),
            f("geometry_lod", "Geometry LOD", "100% (no silent draw-scale cull)", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs:DrawScale=100%"),
            f("shadow_resolution", "Shadow Resolution", "Title native (depth-only shadow PSOs synchronously compiled)", LuffyRuntimeSetting, "crates/larp-gpu/src/pipeline/host.rs"),
            f("reflection_resolution", "Reflection Resolution", "Title native + split-lighting sync fix", LuffyRuntimeSetting, "apps/larp/src/subrender.rs"),
            f("ray_tracing", "Ray-Tracing Configuration", "hardware (DXR Tier 1.1+ / RTX 5060 Tier 1.2)", LuffyRuntimeSetting, "launcher/src-tauri/src/config.rs & larp-gpu/src/rt.rs"),
            f("volumetric_lighting", "Volumetric Lighting", "Title default (no shader shortcuts)", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs"),
            f("ambient_occlusion", "Ambient Occlusion", "Title default", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs"),
            f("crowd_traffic_density", "Crowd & Traffic Density", "100% / 100%", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs"),
            f("draw_distance", "Draw Distance", "100%", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs"),
            f("frame_rate_target", "Frame-Rate Target", "30 FPS cap (frame generation off)", LuffyRuntimeSetting, "apps/larp/src/main.rs & settings.rs"),
        ],
    };

    let luffy_performance = ReferenceProfile {
        id: "luffy-performance".into(),
        name: "Luffy Performance".into(),
        description: "Opt-in tuning profile (never enabled silently in Xbox Accuracy mode) for headroom benchmarking.".into(),
        fields: vec![
            f("output_resolution", "Output Resolution", "1920x1080 or 2560x1440", LuffyRuntimeSetting, "Configurable via LARP_RESOLUTION"),
            f("internal_resolution", "Actual Internal Resolution", "1280x720 (Quality) / 960x544 (Performance)", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs:upscaler_mode"),
            f("dynamic_resolution", "Dynamic Resolution", "Fixed scale factor under external upscaler", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs:upscaler_mode"),
            f("temporal_reconstruction", "Temporal Reconstruction", "DLSS / Streamline (FG off for baseline perf)", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs"),
            f("texture_quality", "Texture Quality", "full (or tuned under VRAM pressure)", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs:texture_detail"),
            f("texture_streaming_budget", "Texture Streaming Budget", "Adaptive CardMem target margin", LuffyRuntimeSetting, "crates/larp-gpu/src/cardmem.rs"),
            f("geometry_lod", "Geometry LOD", "Configurable DrawScale", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs:draw_scale"),
            f("shadow_resolution", "Shadow Resolution", "Async color + sync depth PSOs", LuffyRuntimeSetting, "crates/larp-gpu/src/pipeline/make.rs"),
            f("reflection_resolution", "Reflection Resolution", "Optional Ray Reconstruction denoiser", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs:ray_reconstruction"),
            f("ray_tracing", "Ray-Tracing Configuration", "hardware or off for diagnostic ablation", LuffyRuntimeSetting, "LARP_RT"),
            f("volumetric_lighting", "Volumetric Lighting", "Title configurable", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs"),
            f("ambient_occlusion", "Ambient Occlusion", "Title configurable", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs"),
            f("crowd_traffic_density", "Crowd & Traffic Density", "Configurable 0%-150%", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs"),
            f("draw_distance", "Draw Distance", "Configurable 20%-150%", LuffyRuntimeSetting, "crates/larp-game/src/settings.rs"),
            f("frame_rate_target", "Frame-Rate Target", "30 / 40 / 60 / uncapped", LuffyRuntimeSetting, "LARP_FRAME_RATE"),
        ],
    };

    let mut profiles = vec![series_s, series_x, luffy_accuracy, luffy_performance];
    if let Some(path) = custom_override_path {
        apply_override_file(&mut profiles, path)?;
    }
    Ok(profiles)
}

pub fn write_console_reference_template(console_id: &str, out_path: &Path) -> Result<()> {
    let id = match console_id.trim().to_ascii_lowercase().as_str() {
        "series-x" | "series-x-ref" | "xsx" => "series-x-ref",
        _ => "series-s-ref",
    };
    let name = if id == "series-x-ref" {
        "Xbox Series X Verified Reference Template"
    } else {
        "Xbox Series S Verified Reference Template"
    };
    let keys = [
        ("output_resolution", "Output Resolution"),
        ("internal_resolution", "Actual Internal Resolution"),
        ("dynamic_resolution", "Dynamic Resolution"),
        ("temporal_reconstruction", "Temporal Reconstruction"),
        ("texture_quality", "Texture Quality"),
        ("texture_streaming_budget", "Texture Streaming Budget"),
        ("geometry_lod", "Geometry LOD"),
        ("shadow_resolution", "Shadow Resolution"),
        ("reflection_resolution", "Reflection Resolution"),
        ("ray_tracing", "Ray-Tracing Configuration"),
        ("volumetric_lighting", "Volumetric Lighting"),
        ("ambient_occlusion", "Ambient Occlusion"),
        ("crowd_traffic_density", "Crowd & Traffic Density"),
        ("draw_distance", "Draw Distance"),
        ("frame_rate_target", "Frame-Rate Target"),
    ];
    let fields: Vec<Json> = keys
        .into_iter()
        .map(|(k, label)| {
            Json::obj(vec![
                ("key", Json::Str(k.into())),
                ("label", Json::Str(label.into())),
                ("value", Json::Str("UNKNOWN - replace with measured console data".into())),
                ("provenance", Json::Str("unknown".into())),
                ("source", Json::Str("Populate from genuine console capture (switch provenance to 'verified_console_measurement')".into())),
            ])
        })
        .collect();
    let doc = Json::obj(vec![
        ("_instructions", Json::Str("Set field provenance to 'verified_console_measurement' ONLY for values verified via genuine retail Xbox captures or telemetry.".into())),
        ("consoleTemplate", Json::Str(name.into())),
        (
            "profiles",
            Json::Arr(vec![Json::obj(vec![
                ("id", Json::Str(id.into())),
                ("fields", Json::Arr(fields)),
            ])]),
        ),
    ]);
    if let Some(parent) = out_path.parent() && !parent.as_os_str().is_empty() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(out_path, doc.to_pretty())?;
    Ok(())
}

fn apply_override_file(profiles: &mut [ReferenceProfile], path: &Path) -> Result<()> {
    let text = std::fs::read_to_string(path)?;
    let root = Json::parse(&text)?;
    let Some(arr) = root.get("profiles").and_then(Json::as_arr) else {
        return Ok(());
    };
    for pjson in arr {
        let Some(pid) = pjson.get("id").and_then(Json::as_str) else {
            continue;
        };
        let Some(profile) = profiles.iter_mut().find(|p| p.id == pid) else {
            continue;
        };
        if let Some(fields) = pjson.get("fields").and_then(Json::as_arr) {
            for fjson in fields {
                let Some(key) = fjson.get("key").and_then(Json::as_str) else {
                    continue;
                };
                if let Some(target) = profile.fields.iter_mut().find(|x| x.key == key) {
                    if let Some(v) = fjson.get("value").and_then(Json::as_str) {
                        target.value = v.to_owned();
                    }
                    if let Some(p) = fjson.get("provenance").and_then(Json::as_str) {
                        target.provenance = Provenance::from_str(p);
                    }
                    if let Some(s) = fjson.get("source").and_then(Json::as_str) {
                        target.source = s.to_owned();
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_profiles_never_fake_unknown_console_settings() {
        let profiles = build_profiles(None).unwrap();
        assert_eq!(profiles.len(), 4);
        let xs = &profiles[0];
        // No field in default Series S Reference may claim VerifiedConsoleMeasurement from repo source code alone
        assert!(
            xs.fields
                .iter()
                .all(|x| x.provenance != Provenance::VerifiedConsoleMeasurement),
            "Console reference must not invent verified console measurements from Luffy source"
        );
        let shadow = xs.fields.iter().find(|x| x.key == "shadow_resolution").unwrap();
        assert_eq!(shadow.provenance, Provenance::Unknown);
        let target_fps = xs.fields.iter().find(|x| x.key == "frame_rate_target").unwrap();
        assert_eq!(target_fps.provenance, Provenance::LuffyRuntimeSetting);
    }

    #[test]
    fn custom_reference_override_marks_fields_verified_console_measurement() {
        let dir = std::env::temp_dir();
        let file = dir.join("luffy_ref_profile_test.json");
        std::fs::write(
            &file,
            r#"{"profiles":[{"id":"series-s-ref","fields":[{"key":"shadow_resolution","value":"1024x1024 cascade","provenance":"verified_console_measurement","source":"Retail Series S Capture"}]}]}"#,
        )
        .unwrap();
        let profiles = build_profiles(Some(&file)).unwrap();
        let _ = std::fs::remove_file(&file);
        let shadow = profiles[0].fields.iter().find(|x| x.key == "shadow_resolution").unwrap();
        assert_eq!(shadow.provenance, Provenance::VerifiedConsoleMeasurement);
        assert_eq!(shadow.value, "1024x1024 cascade");
    }

    #[test]
    fn writes_importable_console_reference_template() {
        let p = std::env::temp_dir().join("luffy_console_tpl_test.json");
        write_console_reference_template("series-s", &p).unwrap();
        let profiles = build_profiles(Some(&p)).unwrap();
        let _ = std::fs::remove_file(&p);
        let shadow = profiles[0].fields.iter().find(|x| x.key == "shadow_resolution").unwrap();
        assert_eq!(shadow.provenance, Provenance::Unknown);
    }
}
