//! Opt-in zero-overhead-when-disabled Validator JSONL telemetry stream.
//!
//! Normal gameplay never sets `LARP_VALIDATOR_LOG`, so `enabled()` stays
//! `false` via a single `OnceLock` load and does zero allocations or I/O.

use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, SyncSender};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

static TX: OnceLock<Option<SyncSender<String>>> = OnceLock::new();

fn init_channel() -> Option<SyncSender<String>> {
    let path = std::env::var_os("LARP_VALIDATOR_LOG")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = std::fs::create_dir_all(parent);
    }
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .ok()?;
    let (tx, rx) = mpsc::sync_channel::<String>(2048);
    let _ = std::thread::Builder::new()
        .name("luffy-validator-log".to_owned())
        .spawn(move || drain_writer(file, rx));
    Some(tx)
}

fn drain_writer(file: File, rx: mpsc::Receiver<String>) {
    let mut writer = BufWriter::with_capacity(64 * 1024, file);
    while let Ok(line) = rx.recv() {
        if writer.write_all(line.as_bytes()).is_err() || writer.write_all(b"\n").is_err() {
            break;
        }
        while let Ok(next) = rx.try_recv() {
            if writer.write_all(next.as_bytes()).is_err() || writer.write_all(b"\n").is_err() {
                break;
            }
        }
        let _ = writer.flush();
    }
    let _ = writer.flush();
}

#[inline]
pub fn enabled() -> bool {
    TX.get_or_init(init_channel).is_some()
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
}

fn send(line: String) {
    if let Some(tx) = TX.get_or_init(init_channel) {
        let _ = tx.try_send(line);
    }
}

pub(crate) fn emit_memory_summary(
    card_mb: u64,
    budget_mb: u64,
    target_mb: u64,
    pressure_level: u32,
    free_layer_mb: u64,
    heaps_mb: u64,
    taken_mb: u64,
    kept_mb: u64,
    pipelines_resident: u64,
) {
    if !enabled() {
        return;
    }
    send(format!(
        "{{\"ts_ms\":{},\"kind\":\"memory_summary\",\"card_mb\":{card_mb},\"budget_mb\":{budget_mb},\"target_mb\":{target_mb},\"pressure_level\":{pressure_level},\"free_layer_mb\":{free_layer_mb},\"heaps_mb\":{heaps_mb},\"taken_mb\":{taken_mb},\"kept_mb\":{kept_mb},\"pipelines_resident\":{pipelines_resident}}}",
        now_ms()
    ));
}

pub(crate) fn emit_pressure_change(level: u32, card_over: bool, pool_mb: u64, budget_mb: u64) {
    if !enabled() {
        return;
    }
    send(format!(
        "{{\"ts_ms\":{},\"kind\":\"pressure_change\",\"level\":{level},\"card_over\":{card_over},\"pool_mb\":{pool_mb},\"budget_mb\":{budget_mb}}}",
        now_ms()
    ));
}

pub(crate) fn emit_frame_window(
    fps: f64,
    frame_ms: f64,
    cpu_submit_ms: f64,
    gpu_wait_ms: f64,
    copy_ms: f64,
    draws_per_frame: f64,
    dropped_per_frame: f64,
) {
    if !enabled() {
        return;
    }
    send(format!(
        "{{\"ts_ms\":{},\"kind\":\"frame_window\",\"fps\":{fps:.3},\"frame_ms\":{frame_ms:.3},\"cpu_submit_ms\":{cpu_submit_ms:.3},\"gpu_wait_ms\":{gpu_wait_ms:.3},\"copy_ms\":{copy_ms:.3},\"draws_per_frame\":{draws_per_frame:.1},\"dropped_per_frame\":{dropped_per_frame:.2}}}",
        now_ms()
    ));
}

pub(crate) fn emit_pipeline_stall(key: &str, waited_ms: f64, made_here: bool) {
    if !enabled() {
        return;
    }
    send(format!(
        "{{\"ts_ms\":{},\"kind\":\"pipeline_stall\",\"key\":\"{key}\",\"waited_ms\":{waited_ms:.3},\"made_here\":{made_here}}}",
        now_ms()
    ));
}
