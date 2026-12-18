use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::fs;
use std::io::Read;
use std::path::PathBuf;

pub struct Vision {
    pub dir: PathBuf,
    pub image_limit: Option<u64>,
}

const TOOLS: &[(&str, &str)] = &[
    (
        "get_runtime_status",
        "Requested monitoring state and newest stored frame. Does not assert game liveness.",
    ),
    (
        "get_effective_settings",
        "Recorded graphics and capture settings.",
    ),
    (
        "get_current_frame",
        "Fetch a game PNG. Defaults to latest. Requires server-side image consent.",
    ),
    (
        "get_recent_frames",
        "List recorded frames newest first. Use frame numbers for image requests.",
    ),
    (
        "get_frame_telemetry",
        "Read sampled CPU, GPU, resolution and FPS measurements.",
    ),
    (
        "get_shadow_diagnostics",
        "Inspect shadow-related timings and available measurements. Does not infer visual correctness.",
    ),
    (
        "get_rt_diagnostics",
        "Read separate RT evidence stages and acceleration structure counters.",
    ),
    ("get_pipeline_status", "Read PSO counts and wait time."),
    (
        "get_gpu_memory_status",
        "Read memory budgets, pressure and allocations.",
    ),
    ("get_render_pass_timings", "Read measured GPU passes."),
    (
        "get_recent_anomalies",
        "Read suspected anomalies grouped by capture.",
    ),
    (
        "get_runtime_logs",
        "Read sanitized capture events only. Does not read arbitrary runtime logs.",
    ),
    (
        "get_resource_metadata",
        "Read available surface and allocation metadata.",
    ),
    (
        "get_shader_metadata",
        "Read shader identifiers if recorded.",
    ),
    (
        "capture_diagnostic_bundle",
        "Read the latest stored diagnostic snapshot in memory. No files written.",
    ),
    (
        "compare_captured_frames",
        "Read the last Validator comparison. Run Analyze in Vision to refresh.",
    ),
    (
        "get_build_information",
        "Read the runtime build ID and bridge version.",
    ),
];
const FRAME_FIELDS: &str = "frame session ts_ms elapsed_ms width height dxgi_format marked reason";
const PIPELINE: &str = "draws made_pso loaded_pso making_pso waiting_pso pso_wait_ms";
const MEMORY: &str = "vram_used_mb vram_target_mb vram_budget_mb copies_pool_mb streamed_pool_mb textures_pool_mb rt_pool_mb ram_working_set_mb ram_private_commit_mb pressure_level texture_drop";

fn fields(value: &Value, names: &str) -> Value {
    Value::Object(
        names
            .split_whitespace()
            .filter_map(|k| value.get(k).map(|v| (k.to_owned(), v.clone())))
            .collect(),
    )
}

// Only expose known capture fields. Exclude free text, raw logs, installation
// paths and scene markers even when a future producer adds new metadata.
fn clean(value: &mut Value, field: &str) {
    match value {
        Value::Array(a) => {
            a.truncate(128);
            for item in a {
                clean(item, field);
            }
        }
        Value::Object(map) => {
            let allowed = match field {
                "" => {
                    "enabled interval_secs max_frames rt rt_sample_ts_ms telemetry gpu_passes anomalies effective_settings build_id shader_ids shadow_latency_ms shadow_latency_frames comparison"
                }
                "telemetry" => {
                    "ts_ms frame rendered_fps displayed_fps dt_ms fg_multiplier fg_backend cpu_submit_ms gpu_wait_ms present_ms thin_wait_ms reflex_ms frame_wait_ms heapfeed_ms copies_ms internal_res internal_res_known output_res upscaler state"
                }
                "effective_settings" => {
                    "upscaler frame_generation rt_enabled internal_res internal_res_known output_res"
                }
                "rt" => {
                    "hardware_rt_supported dxr_tier rt_requested rt_enabled rt_workload_submitted rt_workload_executed rt_output_consumed rt_visual_verified inline_query_lanes_sample blas_table_generation programs_since_report blas_builds_total blas_updates_total tlas_builds_total tlas_updates_total rehydrates_total updates_downgraded_total scratch_shortfalls_recovered_total host_tlas_bindings_total walker_bindings_total structures_alive top_levels_alive as_memory_bytes"
                }
                "programs_since_report" => "shader_hash host_bindings empty_bindings dropped walks",
                "gpu_passes" => "ts_ms frames gfx_ms compute_ms rt_ms passes",
                "passes" => "name queue avg_ms stretches longest_ms is_rt",
                "anomalies" => "frame kind status region confidence probe",
                "comparison" => {
                    "ssim psnr_db identical mean_rgb_delta region_xywh changed_fraction previous_frame frame_gap elapsed_ms"
                }
                _ => "",
            };
            map.retain(|k, v| {
                let present = |keys: &str| keys.split_whitespace().any(|key| key == k);
                if present(allowed)
                    || (field.is_empty() && present(FRAME_FIELDS))
                    || (field == "telemetry" && (present(PIPELINE) || present(MEMORY)))
                {
                    clean(v, k);
                    true
                } else {
                    false
                }
            });
        }
        Value::String(s) => {
            let string_field = matches!(
                field,
                "session"
                    | "reason"
                    | "build_id"
                    | "shader_hash"
                    | "fg_backend"
                    | "frame_generation"
                    | "upscaler"
                    | "state"
                    | "queue"
                    | "name"
                    | "kind"
                    | "status"
                    | "confidence"
                    | "probe"
            );
            if !string_field
                || s.len() > 96
                || (s != "Original/OWN"
                    && !s
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b" ._+-()[]".contains(&c)))
            {
                *value = Value::Null;
            }
        }
        _ => {}
    }
}

fn regular(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        } // FILE_ATTRIBUTE_REPARSE_POINT
    }
    meta.is_file()
}

impl Vision {
    pub fn list(&self) -> Value {
        let tools: Vec<_> = TOOLS
            .iter()
            .map(|&(name, description)| {
                let props = match name {
                    "get_current_frame" | "get_frame_telemetry" => {
                        json!({"frame":{"type":"integer","minimum":0}})
                    }
                    "get_recent_frames" | "get_recent_anomalies" | "get_runtime_logs" => {
                        json!({"limit":{"type":"integer","minimum":1,"maximum":30}})
                    }
                    _ => json!({}),
                };
                json!({"name":name,"description":description,
              "annotations":{"readOnlyHint":true,"openWorldHint":false},
              "inputSchema":{"type":"object","properties":props,"additionalProperties":false}})
            })
            .collect();
        json!({"tools":tools})
    }

    pub fn valid(&self, name: &str, args: &Value) -> bool {
        TOOLS.iter().any(|t| t.0 == name)
            && args.as_object().is_some_and(|obj| {
                obj.iter().all(|(key, value)| match name {
                    "get_current_frame" | "get_frame_telemetry" => key == "frame" && value.is_u64(),
                    "get_recent_frames" | "get_recent_anomalies" | "get_runtime_logs" => {
                        key == "limit" && matches!(value.as_u64(), Some(1..=30))
                    }
                    _ => false,
                })
            })
    }

    fn read(&self, name: &str, limit: u64) -> Option<Vec<u8>> {
        let path = self.dir.join(name);
        let meta = path.symlink_metadata().ok()?;
        if !regular(&meta) || meta.len() > limit {
            return None;
        }
        let mut opts = fs::OpenOptions::new();
        opts.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            opts.custom_flags(0x00200000); // FILE_FLAG_OPEN_REPARSE_POINT
        }
        let file = opts.open(path).ok()?;
        if !regular(&file.metadata().ok()?) {
            return None;
        }
        let mut data = Vec::new();
        file.take(limit + 1).read_to_end(&mut data).ok()?;
        (data.len() as u64 <= limit).then_some(data)
    }

    fn json(&self, name: &str) -> Option<Value> {
        let mut data: Value = serde_json::from_slice(&self.read(name, 64 * 1024)?).ok()?;
        clean(&mut data, "");
        Some(data)
    }

    fn frames(&self) -> Vec<(String, Value)> {
        let mut frames = vec![];
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return frames;
        };
        for entry in entries.take(1024).flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let Some(stem) = name.strip_suffix(".json") else {
                continue;
            };
            let Some(digits) = stem.strip_prefix("frame-") else {
                continue;
            };
            if !digits.bytes().all(|x| x.is_ascii_digit()) {
                continue;
            }
            let Ok(n) = digits.parse::<u64>() else {
                continue;
            };
            let Some(data) = self.json(&name) else {
                continue;
            };
            if data["frame"].as_u64() != Some(n) || !data["ts_ms"].is_u64() {
                continue;
            }
            frames.push((stem.to_owned(), data));
        }
        frames.sort_unstable_by_key(|(_, v)| {
            std::cmp::Reverse((v["ts_ms"].as_u64(), v["frame"].as_u64()))
        });
        frames.truncate(120);
        frames
    }

    pub fn call(&self, name: &str, args: &Value) -> Result<(Value, Option<Value>), &'static str> {
        let frames = self.frames();
        let limit = args["limit"].as_u64().unwrap_or(10) as usize;
        let controls = self.json("control.json").unwrap_or_default();
        let settings = fields(&controls, "enabled interval_secs max_frames");
        let mut image = None;
        let data = match name {
            "get_runtime_status" => {
                json!({"requested":settings,"images_allowed":self.image_limit.is_some(),"available":frames.len(),
              "latest":frames.first().map(|(_,f)|fields(f,FRAME_FIELDS))})
            }
            "get_recent_frames" | "get_runtime_logs" | "get_recent_anomalies" => {
                let keys = match name {
                    "get_runtime_logs" => "ts_ms frame marked reason",
                    "get_recent_anomalies" => "ts_ms frame anomalies",
                    _ => FRAME_FIELDS,
                };
                let rows: Vec<_> = frames
                    .iter()
                    .take(limit)
                    .map(|(_, f)| fields(f, keys))
                    .collect();
                json!({"frames":rows})
            }
            "compare_captured_frames" => {
                let report = self
                    .json("report.json")
                    .ok_or("Run Analyze in Vision first.")?;
                fields(&report, "frame comparison")
            }
            _ => {
                let (stem, f) = frames
                    .iter()
                    .find(|(_, f)| args.get("frame").is_none_or(|wanted| *wanted == f["frame"]))
                    .ok_or("No matching capture. Start Vision or capture manually.")?;
                let t = &f["telemetry"];
                let passes = &f["gpu_passes"];
                let mut result = fields(f, FRAME_FIELDS);
                match name {
                    "get_current_frame" => {
                        let limit = self.image_limit.ok_or(
                            "Image sharing disabled. Explicit --allow-images consent required.",
                        )?;
                        let bytes = self
                            .read(&format!("{stem}.png"), limit)
                            .ok_or("PNG unavailable or exceeds size limit.")?;
                        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n")
                            || !bytes.ends_with(b"IEND\xaeB\x60\x82")
                            || self
                                .json(&format!("{stem}.json"))
                                .is_none_or(|fresh| fresh["ts_ms"] != f["ts_ms"])
                        {
                            return Err("Incomplete or rotated capture. Retry.");
                        }
                        image = Some(
                            json!({"type":"image","mimeType":"image/png","data":STANDARD.encode(bytes)}),
                        );
                    }
                    "get_effective_settings" => {
                        result["capture"] = settings;
                        result["settings"] = f["effective_settings"].clone();
                        result["observed"] = fields(
                            t,
                            "internal_res internal_res_known output_res upscaler fg_multiplier fg_backend",
                        );
                    }
                    "get_frame_telemetry" => result["telemetry"] = t.clone(),
                    "get_shadow_diagnostics" => {
                        let shadows: Vec<_> = passes["passes"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter(|p| {
                                p["name"]
                                    .as_str()
                                    .is_some_and(|s| s.to_ascii_lowercase().contains("shadow"))
                            })
                            .collect();
                        result["shadow_passes"] = json!(shadows);
                        result["latency_ms"] = f["shadow_latency_ms"].clone();
                        result["latency_frames"] = f["shadow_latency_frames"].clone();
                    }
                    "get_rt_diagnostics" => {
                        result["rt"] = f["rt"].clone();
                        result["rt_sample_ts_ms"] = f["rt_sample_ts_ms"].clone();
                    }
                    "get_pipeline_status" => result["pipeline"] = fields(t, PIPELINE),
                    "get_gpu_memory_status" => result["memory"] = fields(t, MEMORY),
                    "get_render_pass_timings" => result["gpu_passes"] = passes.clone(),
                    "get_resource_metadata" => {
                        result["resources"] = fields(
                            t,
                            "internal_res internal_res_known output_res textures_pool_mb rt_pool_mb copies_pool_mb",
                        )
                    }
                    "get_shader_metadata" => {
                        result["programs_since_report"] = f["rt"]["programs_since_report"].clone();
                    }
                    "capture_diagnostic_bundle" => {
                        result["snapshot"] = fields(
                            f,
                            "rt rt_sample_ts_ms telemetry gpu_passes anomalies effective_settings build_id",
                        )
                    }
                    "get_build_information" => {
                        result["runtime"] = f["build_id"].clone();
                        result["bridge"] = json!(env!("CARGO_PKG_VERSION"));
                    }
                    _ => return Err("Unknown tool"),
                }
                result
            }
        };
        Ok((data, image))
    }
}
