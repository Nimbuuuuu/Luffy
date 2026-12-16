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

/// Builds the 4 reference profiles using ONLY verified repo evidence, honest
/// inferences from public console hardware documentation/code offsets, and
/// explicit `Unknown` flags where no authorized console dump has populated them.
pub fn build_profiles(custom_override_path: Option<&Path>) -> Result<Vec<ReferenceProfile>> {
    use Provenance::{Inferred, Unknown, Verified};

    let series_s = ReferenceProfile {
        id: "series-s-ref".into(),
        name: "Xbox Series S Reference".into(),
        description: "Baseline Series S target behavior; unverified console internal presets marked Unknown until populated from authorized capture data.".into(),
        fields: vec![
            f("output_resolution", "Output Resolution", "1920x1080", Verified, "crates/larp-game/src/settings.rs (default Series S output / TAAU note)"),
            f("internal_resolution", "Actual Internal Resolution", "1280x720 (static/base TAAU scale noted; dynamic range unknown)", Inferred, "crates/larp-game/src/settings.rs:447 ('At 1920x1080 it renders at 1280x720')"),
            f("dynamic_resolution", "Dynamic Resolution", "Unknown on console without retail telemetry", Unknown, "Not hardcoded in Luffy workspace"),
            f("temporal_reconstruction", "Temporal Reconstruction", "Title built-in TAAU", Verified, "crates/larp-game/src/settings.rs (upscaler=off -> Game Default TAAU)"),
            f("texture_quality", "Texture Quality", "Console streaming pool bounded by 7,776 MiB standard memory", Inferred, "crates/larp-gpu/src/console.rs:title_memory(SeriesS)"),
            f("texture_streaming_budget", "Texture Streaming Budget", "7,776 MiB unified console memory ceiling", Verified, "crates/larp-gpu/src/console.rs:25"),
            f("geometry_lod", "Geometry LOD", "Title default (100% lod_scale / grass_lod)", Verified, "crates/larp-game/src/settings.rs (DrawScale default 100%)"),
            f("shadow_resolution", "Shadow Resolution", "Unknown (title internal cascade table)", Unknown, "No retail console capture imported"),
            f("reflection_resolution", "Reflection Resolution", "Unknown (title internal RT/SSR config)", Unknown, "No retail console capture imported"),
            f("ray_tracing", "Ray-Tracing Configuration", "Hardware inline RayQuery / BVH enabled where title dispatches", Inferred, "crates/larp-gpu/src/rt.rs"),
            f("volumetric_lighting", "Volumetric Lighting", "Unknown (title internal volumetrics_quality default)", Unknown, "No retail console capture imported"),
            f("ambient_occlusion", "Ambient Occlusion", "Unknown", Unknown, "No retail console capture imported"),
            f("crowd_traffic_density", "Crowd & Traffic Density", "100% baseline spawn multiplier", Verified, "crates/larp-game/src/settings.rs (Crowd/Traffic default 100%)"),
            f("draw_distance", "Draw Distance", "100% baseline draw scale", Verified, "crates/larp-game/src/settings.rs"),
            f("frame_rate_target", "Frame-Rate Target", "30 FPS (33.33 ms interval)", Verified, "crates/larp-gpu/src/frame.rs & settings.rs:frame_rate=30"),
        ],
    };

    let series_x = ReferenceProfile {
        id: "series-x-ref".into(),
        name: "Xbox Series X Reference".into(),
        description: "Baseline Series X target behavior; unverified internal title presets remain Unknown unless imported.".into(),
        fields: vec![
            f("output_resolution", "Output Resolution", "3840x2160", Verified, "crates/larp-game/src/settings.rs (default Series X output)"),
            f("internal_resolution", "Actual Internal Resolution", "Unknown exact DRS floor/ceiling on Series X", Unknown, "No retail Series X capture imported"),
            f("dynamic_resolution", "Dynamic Resolution", "Unknown on console without retail telemetry", Unknown, "Not hardcoded in Luffy workspace"),
            f("temporal_reconstruction", "Temporal Reconstruction", "Title built-in TAAU", Verified, "crates/larp-game/src/settings.rs (upscaler=off)"),
            f("texture_quality", "Texture Quality", "Console full streamed tiers (10 GiB GPU + 3.5 GiB standard)", Inferred, "crates/larp-gpu/src/console.rs:title_memory(SeriesX)"),
            f("texture_streaming_budget", "Texture Streaming Budget", "10,240 MiB GPU-optimal + 3,584 MiB standard", Verified, "crates/larp-gpu/src/console.rs:24"),
            f("geometry_lod", "Geometry LOD", "Title default (100%)", Verified, "crates/larp-game/src/settings.rs"),
            f("shadow_resolution", "Shadow Resolution", "Unknown", Unknown, "No retail console capture imported"),
            f("reflection_resolution", "Reflection Resolution", "Unknown", Unknown, "No retail console capture imported"),
            f("ray_tracing", "Ray-Tracing Configuration", "Hardware inline RayQuery / BVH enabled where title dispatches", Inferred, "crates/larp-gpu/src/rt.rs"),
            f("volumetric_lighting", "Volumetric Lighting", "Unknown", Unknown, "No retail console capture imported"),
            f("ambient_occlusion", "Ambient Occlusion", "Unknown", Unknown, "No retail console capture imported"),
            f("crowd_traffic_density", "Crowd & Traffic Density", "100% baseline", Verified, "crates/larp-game/src/settings.rs"),
            f("draw_distance", "Draw Distance", "100% baseline", Verified, "crates/larp-game/src/settings.rs"),
            f("frame_rate_target", "Frame-Rate Target", "30 FPS (33.33 ms)", Verified, "crates/larp-game/src/settings.rs:frame_rate"),
        ],
    };

    let luffy_accuracy = ReferenceProfile {
        id: "luffy-accuracy".into(),
        name: "Luffy Native Accuracy".into(),
        description: "Phase 1/2 Xbox Accuracy defaults enforced by apps/larp config on RTX 5060 8 GB Windows x64.".into(),
        fields: vec![
            f("output_resolution", "Output Resolution", "1920x1080 (Series S profile default)", Verified, "apps/larp/src/main.rs:show_config & settings.rs"),
            f("internal_resolution", "Actual Internal Resolution", "1280x720 (Title TAAU 2/3) or Native 1920x1080 in dev test", Verified, "crates/larp-game/src/settings.rs"),
            f("dynamic_resolution", "Dynamic Resolution", "Follows title scaling_mode when upscaler=off", Verified, "crates/larp-game/src/settings.rs:669"),
            f("temporal_reconstruction", "Temporal Reconstruction", "off (Title built-in TAAU preserved; no forced DLSS)", Verified, "apps/larp/src/main.rs:show_config & launcher config default"),
            f("texture_quality", "Texture Quality", "full (0 mip drop enforced in Accuracy mode)", Verified, "crates/larp-game/src/settings.rs:texture_detail=full"),
            f("texture_streaming_budget", "Texture Streaming Budget", "Live DXGI budget minus CardMem safety margin", Verified, "crates/larp-gpu/src/cardmem.rs"),
            f("geometry_lod", "Geometry LOD", "100% (no silent draw-scale cull)", Verified, "crates/larp-game/src/settings.rs:DrawScale=100%"),
            f("shadow_resolution", "Shadow Resolution", "Title native (depth-only shadow PSOs synchronously compiled)", Verified, "crates/larp-gpu/src/pipeline/host.rs:is_depth_tested_geometry"),
            f("reflection_resolution", "Reflection Resolution", "Title native + split-lighting sync fix", Verified, "apps/larp/src/subrender.rs"),
            f("ray_tracing", "Ray-Tracing Configuration", "hardware (DXR Tier 1.1+ / RTX 5060 Tier 1.2)", Verified, "launcher/src-tauri/src/config.rs & larp-gpu/src/rt.rs"),
            f("volumetric_lighting", "Volumetric Lighting", "Title default (no shader shortcuts)", Verified, "crates/larp-game/src/settings.rs"),
            f("ambient_occlusion", "Ambient Occlusion", "Title default", Verified, "crates/larp-game/src/settings.rs"),
            f("crowd_traffic_density", "Crowd & Traffic Density", "100% / 100%", Verified, "crates/larp-game/src/settings.rs"),
            f("draw_distance", "Draw Distance", "100%", Verified, "crates/larp-game/src/settings.rs"),
            f("frame_rate_target", "Frame-Rate Target", "30 FPS cap (no frame generation)", Verified, "apps/larp/src/main.rs & settings.rs"),
        ],
    };

    let luffy_performance = ReferenceProfile {
        id: "luffy-performance".into(),
        name: "Luffy Performance".into(),
        description: "Opt-in tuning profile (never enabled silently in Xbox Accuracy mode) for headroom benchmarking.".into(),
        fields: vec![
            f("output_resolution", "Output Resolution", "1920x1080 or 2560x1440", Verified, "Configurable via LARP_RESOLUTION"),
            f("internal_resolution", "Actual Internal Resolution", "1280x720 (Quality) / 960x544 (Performance)", Verified, "crates/larp-game/src/settings.rs:upscaler_mode"),
            f("dynamic_resolution", "Dynamic Resolution", "Fixed scale factor under external upscaler", Verified, "crates/larp-game/src/settings.rs:upscaler_mode"),
            f("temporal_reconstruction", "Temporal Reconstruction", "DLSS / Streamline + optional Frame Gen (non-accuracy opt-in)", Verified, "crates/larp-game/src/settings.rs"),
            f("texture_quality", "Texture Quality", "full (or 1-2 levels down on <= 6 GB VRAM)", Verified, "crates/larp-game/src/settings.rs:texture_detail"),
            f("texture_streaming_budget", "Texture Streaming Budget", "Adaptive CardMem target margin", Verified, "crates/larp-gpu/src/cardmem.rs"),
            f("geometry_lod", "Geometry LOD", "Configurable DrawScale", Verified, "crates/larp-game/src/settings.rs:draw_scale"),
            f("shadow_resolution", "Shadow Resolution", "Async color + sync depth PSOs", Verified, "crates/larp-gpu/src/pipeline/make.rs"),
            f("reflection_resolution", "Reflection Resolution", "Optional Ray Reconstruction denoiser", Verified, "crates/larp-game/src/settings.rs:ray_reconstruction"),
            f("ray_tracing", "Ray-Tracing Configuration", "hardware or off for uncapped ablation", Verified, "LARP_RT"),
            f("volumetric_lighting", "Volumetric Lighting", "Title configurable", Verified, "crates/larp-game/src/settings.rs"),
            f("ambient_occlusion", "Ambient Occlusion", "Title configurable", Verified, "crates/larp-game/src/settings.rs"),
            f("crowd_traffic_density", "Crowd & Traffic Density", "Configurable 0%-150%", Verified, "crates/larp-game/src/settings.rs"),
            f("draw_distance", "Draw Distance", "Configurable 20%-150%", Verified, "crates/larp-game/src/settings.rs"),
            f("frame_rate_target", "Frame-Rate Target", "30 / 40 / 60 / uncapped", Verified, "LARP_FRAME_RATE"),
        ],
    };

    let mut profiles = vec![series_s, series_x, luffy_accuracy, luffy_performance];
    if let Some(path) = custom_override_path {
        apply_override_file(&mut profiles, path)?;
    }
    Ok(profiles)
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
        let shadow = xs.fields.iter().find(|x| x.key == "shadow_resolution").unwrap();
        assert_eq!(shadow.provenance, Provenance::Unknown);
        let target_fps = xs.fields.iter().find(|x| x.key == "frame_rate_target").unwrap();
        assert_eq!(target_fps.provenance, Provenance::Verified);
    }

    #[test]
    fn custom_reference_override_marks_fields_verified() {
        let dir = std::env::temp_dir();
        let file = dir.join("luffy_ref_profile_test.json");
        std::fs::write(
            &file,
            r#"{"profiles":[{"id":"series-s-ref","fields":[{"key":"shadow_resolution","value":"1024x1024 cascade","provenance":"verified","source":"Retail Series S Capture"}]}]}"#,
        )
        .unwrap();
        let profiles = build_profiles(Some(&file)).unwrap();
        let _ = std::fs::remove_file(&file);
        let shadow = profiles[0].fields.iter().find(|x| x.key == "shadow_resolution").unwrap();
        assert_eq!(shadow.provenance, Provenance::Verified);
        assert_eq!(shadow.value, "1024x1024 cascade");
    }
}
