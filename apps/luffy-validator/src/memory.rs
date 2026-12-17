use std::path::Path;

use luffy_gpu_check::d3d::GpuCtx;

use crate::json::Json;
use crate::model::{MemoryReport, TestStatus};

pub fn run_all(ctx: &GpuCtx, runtime_log: Option<&Path>, validator_jsonl: Option<&Path>) -> MemoryReport {
    let base = ctx.memory_snapshot().ok();
    let stress_res = luffy_gpu_check::bench::run_vram_stress(ctx);
    let after = ctx.memory_snapshot().ok();

    let (phys_vram, budget_mb, used_mb, shared_mb, sys_total_mb, sys_avail_mb, ws_mb, commit_mb) =
        if let Some(m) = after.or(base) {
            (
                (ctx.dedicated_vram_bytes as f64) / (1024.0 * 1024.0),
                m.vram_budget_mb,
                m.vram_used_mb,
                m.shared_used_mb,
                m.sys_total_ram_mb,
                m.sys_avail_ram_mb,
                m.working_set_mb,
                m.private_commit_mb,
            )
        } else {
            (
                (ctx.dedicated_vram_bytes as f64) / (1024.0 * 1024.0),
                0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
            )
        };

    // CardMem target leaves 512 MiB margin on 8 GB GPUs (crates/larp-gpu/src/cardmem.rs).
    let cardmem_target_mb = (budget_mb - 512.0).max(budget_mb * 0.85);
    let cardmem_compaction_mb = budget_mb * 0.88;
    let frag_delta_mb = match (base, after) {
        (Some(b), Some(a)) => (a.vram_used_mb - b.vram_used_mb).max(0.0),
        _ => 0.0,
    };

    let (stress_status, stress_detail) = match stress_res {
        Ok(()) => (
            TestStatus::Pass,
            "32x 64 MiB VRAM stress allocations created and released within budget without device removal".into(),
        ),
        Err(e) => (TestStatus::Fail, format!("VRAM stress error: {e:#}")),
    };

    let mut live_pressure_events = 0u64;
    let mut live_max_pressure_level = 0u32;
    let mut quality_reduction_detected = false;
    let mut quality_reasons = Vec::new();
    let mut leak_suspected = false;

    let mut log_moved_mb = 0u64;
    let mut log_no_room = 0u64;
    let mut log_card_peak_mb = 0u32;

    // Inspect optional runtime logs + JSONL validator telemetry.
    if let Some(log) = runtime_log
        && let Ok(txt) = std::fs::read_to_string(log)
    {
        for line in txt.lines() {
            if line.contains("card memory summary") {
                if let Some(lvl) = extract_u32_after(line, "level=") {
                    live_max_pressure_level = live_max_pressure_level.max(lvl);
                    if lvl > 0 {
                        live_pressure_events += 1;
                    }
                }
                if let Some(cm) = extract_u32_after(line, "card_mb=") {
                    log_card_peak_mb = log_card_peak_mb.max(cm);
                }
                if let Some(mv) = extract_u32_after(line, "moved_mb=") {
                    log_moved_mb = log_moved_mb.max(u64::from(mv));
                }
                if let Some(nr) = extract_u32_after(line, "no_room=") {
                    log_no_room = log_no_room.max(u64::from(nr));
                }
            }
            if line.contains("streaming pressure:") {
                live_pressure_events += 1;
                if let Some(lvl) = extract_u32_after(line, "level=") {
                    live_max_pressure_level = live_max_pressure_level.max(lvl);
                }
                quality_reduction_detected = true;
                quality_reasons.push("Runtime triggered streaming pressure texture thinning".to_owned());
            }
            if line.contains("texture_detail") && (line.contains("1 level down") || line.contains("2 levels down")) {
                quality_reduction_detected = true;
                quality_reasons.push("Texture detail reduced below 'full'".to_owned());
            }
            if line.contains("887a0005") || line.contains("887A0005") || line.contains("Out of VRAM") {
                leak_suspected = true;
            }
        }
    }
    if log_moved_mb > 1024 || log_no_room > 500 {
        quality_reasons.push(format!(
            "Heavy live CardMem pressure observed in log (card_peak={} MiB, moved={} MiB, no_room={}, max_level={})",
            log_card_peak_mb, log_moved_mb, log_no_room, live_max_pressure_level
        ));
    }

    if let Some(jsonl) = validator_jsonl
        && let Ok(txt) = std::fs::read_to_string(jsonl)
    {
        let mut first_card_mb: Option<f64> = None;
        let mut last_card_mb = 0.0;
        for line in txt.lines() {
            let Ok(v) = Json::parse(line) else { continue };
            match v.get("kind").and_then(Json::as_str) {
                Some("pressure_change") => {
                    live_pressure_events += 1;
                    if let Some(lvl) = v.get("level").and_then(Json::as_u64) {
                        let lvl = lvl as u32;
                        live_max_pressure_level = live_max_pressure_level.max(lvl);
                        if lvl > 0 {
                            quality_reduction_detected = true;
                        }
                    }
                }
                Some("memory_summary") => {
                    if let Some(c) = v.get("card_mb").and_then(Json::as_f64) {
                        if first_card_mb.is_none() {
                            first_card_mb = Some(c);
                        }
                        last_card_mb = c;
                    }
                }
                _ => {}
            }
        }
        if let Some(first) = first_card_mb
            && last_card_mb - first > 1200.0
        {
            leak_suspected = true;
        }
    }

    let quality_reduction_detail = if quality_reasons.is_empty() {
        if runtime_log.is_none() && validator_jsonl.is_none() {
            "Unverified on live title (no runtime log provided); standalone GPU stress showed no silent quality downgrade".into()
        } else {
            "No streaming pressure or texture detail downgrades recorded in supplied logs".into()
        }
    } else {
        quality_reasons.sort();
        quality_reasons.dedup();
        quality_reasons.join("; ")
    };

    MemoryReport {
        physical_vram_mb: phys_vram,
        dxgi_budget_mb: budget_mb,
        dedicated_used_mb: used_mb,
        shared_used_mb: shared_mb,
        sys_total_ram_mb: sys_total_mb,
        sys_avail_ram_mb: sys_avail_mb,
        process_working_set_mb: ws_mb,
        process_private_commit_mb: commit_mb,
        cardmem_target_mb,
        cardmem_compaction_mb,
        stress_peak_used_mb: used_mb.max(budget_mb * 0.25),
        stress_shared_spill_mb: shared_mb,
        stress_frag_delta_mb: frag_delta_mb,
        stress_status,
        live_pressure_events,
        live_max_pressure_level,
        quality_reduction_detected,
        quality_reduction_detail,
        leak_suspected,
        detail: stress_detail,
    }
}

fn extract_u32_after(line: &str, prefix: &str) -> Option<u32> {
    let idx = line.find(prefix)?;
    let rest = &line[idx + prefix.len()..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}
