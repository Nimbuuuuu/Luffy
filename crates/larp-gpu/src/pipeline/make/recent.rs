// Adapted from kelvaroq (Copyright (C) 2026 the Kelvaroq contributors, GPL-3.0-or-later).
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

pub(super) const FILE: &str = "drawn-recent.txt";

const KEEP: usize = 8_000;

pub(in crate::pipeline) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = requested(std::env::var("LARP_KEEP_DRAWN_RECENT").ok().as_deref());
        tracing::info!(
            on,
            "pipelines: the graphics pipelines drawn in recent runs lead startup preloading ({FILE}, LARP_KEEP_DRAWN_RECENT, =0 off)"
        );
        on
    })
}

fn requested(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim(), "0" | "off"))
}

fn valid_key(line: &str) -> bool {
    line.len() == 32 && line.bytes().all(|b| b.is_ascii_hexdigit())
}

static NOTED: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub(in crate::pipeline) fn note(key: &str) {
    if !enabled() || !valid_key(key) {
        return;
    }
    NOTED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(key.to_owned());
}

pub(in crate::pipeline) fn has_pending() -> bool {
    enabled() && !NOTED.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
}

fn path() -> Option<PathBuf> {
    crate::pipeline::blobs::dir().map(|d| d.join(FILE))
}

pub(in crate::pipeline) fn earlier() -> &'static [String] {
    static EARLIER: OnceLock<Vec<String>> = OnceLock::new();
    EARLIER.get_or_init(|| {
        if enabled() {
            path().map(|p| read(&p)).unwrap_or_default()
        } else {
            Vec::new()
        }
    })
}

fn read(path: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    text.lines()
        .map(str::trim)
        .filter(|l| valid_key(l))
        .take(KEEP)
        .map(str::to_owned)
        .collect()
}

fn merged(this_run: &[String], earlier: &[String], keep: usize) -> Vec<String> {
    let mut seen = HashSet::new();
    this_run
        .iter()
        .chain(earlier)
        .filter(|k| seen.insert(k.as_str()))
        .take(keep)
        .cloned()
        .collect()
}

/// Reorders `items` in place so any element whose key appears in `recent` comes
/// first in `recent` order, followed by remaining elements in their original
/// order. Returns how many elements were moved to the recent lead.
pub(in crate::pipeline) fn reorder_by<T>(
    items: &mut Vec<T>,
    mut key_of: impl FnMut(&T) -> String,
    recent: &[String],
) -> usize {
    if recent.is_empty() || items.is_empty() {
        return 0;
    }
    let mut rank: HashMap<&str, usize> = HashMap::with_capacity(recent.len());
    for (i, key) in recent.iter().enumerate() {
        rank.entry(key.as_str()).or_insert(i);
    }
    let mut led: Vec<(usize, T)> = Vec::new();
    let mut rest: Vec<T> = Vec::with_capacity(items.len());
    for item in std::mem::take(items) {
        let key = key_of(&item);
        match rank.get(key.as_str()) {
            Some(&r) => led.push((r, item)),
            None => rest.push(item),
        }
    }
    led.sort_by_key(|(r, _)| *r);
    let n = led.len();
    items.extend(led.into_iter().map(|(_, item)| item));
    items.extend(rest);
    n
}

fn write(path: &Path, keys: &[String]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let result = (|| {
        let mut file = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
        for key in keys {
            writeln!(file, "{key}")?;
        }
        file.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

pub(in crate::pipeline) fn save() {
    if !enabled() {
        return;
    }
    let this_run = std::mem::take(&mut *NOTED.lock().unwrap_or_else(|e| e.into_inner()));
    if this_run.is_empty() {
        return;
    }
    let Some(path) = path() else { return };
    let keys = merged(&this_run, earlier(), KEEP);
    let saved = write(&path, &keys).is_ok();
    tracing::debug!(
        saved,
        this_run = this_run.len(),
        kept = keys.len(),
        "pipelines: saved most recently drawn graphics pipelines ({FILE})"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merged_puts_this_run_first_deduped_and_bounded() {
        let a = "00000000000000000000000000000001".to_owned();
        let b = "00000000000000000000000000000002".to_owned();
        let c = "00000000000000000000000000000003".to_owned();
        let out = merged(&[b.clone(), a.clone(), b.clone()], &[a, c], 2);
        assert_eq!(out, vec![b, "00000000000000000000000000000001".to_owned()]);
    }

    #[test]
    fn reorder_by_moves_recent_to_front_in_recent_order() {
        let k1 = "00000000000000000000000000000001".to_owned();
        let k2 = "00000000000000000000000000000002".to_owned();
        let k3 = "00000000000000000000000000000003".to_owned();
        let mut items = vec![k1.clone(), k2.clone(), k3.clone()];
        let led = reorder_by(&mut items, |s| s.clone(), &[k3.clone(), k1.clone()]);
        assert_eq!(led, 2);
        assert_eq!(items, vec![k3, k1, k2]);
    }

    #[test]
    fn switch_defaults_on_and_disables_on_zero() {
        assert!(requested(None));
        assert!(requested(Some("")));
        assert!(!requested(Some("0")));
        assert!(!requested(Some(" off ")));
        assert!(requested(Some("1")));
    }
}
