//! Idle residency tracking and safe eviction for non-compute graphics PSOs.
//!
//! Adapted in spirit from Kelvaroq's `pipeline/make/zones/residency.rs`
//! (GPL-3.0-or-later): keeps frequently drawn, compute, and lasting PSOs
//! pinned via [`HostLease::Permanent`], while allowing transient neighborhood
//! graphics PSOs to be evicted from RAM/driver memory when idle and reloaded
//! rapidly from their on-disk PSO blob when revisited.

use std::ops::Deref;
use std::sync::atomic::{
    AtomicBool, AtomicU64,
    Ordering::{Acquire, Relaxed, Release},
};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use super::super::host::HostPipeline;

/// Idle duration (ms) before an unused, non-common graphics PSO is eligible
/// for eviction from in-memory residency (`LARP_PIPELINE_EVICT_MS`, `0` off).
/// Default off (`0`) so revisited street/car PSOs stay loaded during fast travel.
const DEFAULT_EVICT_IDLE_MS: u64 = 0;

/// Distinct frames a graphics PSO must be drawn in before being promoted to
/// permanent common residency so core UI/sky/post-process shaders never evict.
const COMMON_DRAW_FRAMES: u64 = 128;

pub(super) fn evict_idle_ms() -> u64 {
    static MS: OnceLock<u64> = OnceLock::new();
    *MS.get_or_init(|| {
        parse_evict_idle_ms(std::env::var("LARP_PIPELINE_EVICT_MS").ok().as_deref())
    })
}

fn parse_evict_idle_ms(value: Option<&str>) -> u64 {
    match value.map(str::trim) {
        Some(v) if matches!(v.to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no") => 0,
        Some(v) => v
            .parse::<u64>()
            .map_or(DEFAULT_EVICT_IDLE_MS, |ms| ms.clamp(5_000, 3_600_000)),
        None => DEFAULT_EVICT_IDLE_MS,
    }
}

static EVICTED: AtomicU64 = AtomicU64::new(0);
static RELOADED: AtomicU64 = AtomicU64::new(0);
static RESIDENT: AtomicU64 = AtomicU64::new(0);

pub(super) fn note_reloaded() {
    RELOADED.fetch_add(1, Relaxed);
}

pub(super) fn evicted() -> u64 {
    EVICTED.load(Relaxed)
}

pub(super) fn reloaded() -> u64 {
    RELOADED.load(Relaxed)
}

pub(super) fn resident_evictable() -> u64 {
    RESIDENT.load(Relaxed)
}

/// Borrowed or pinned handle keeping a `HostPipeline` alive for a draw or
/// dispatch even if a background sweep evicts the pipeline slot right after.
pub(crate) enum HostLease<'a> {
    Permanent(&'a HostPipeline),
    Pinned(Arc<HostPipeline>),
}

impl Deref for HostLease<'_> {
    type Target = HostPipeline;

    #[inline]
    fn deref(&self) -> &Self::Target {
        match self {
            Self::Permanent(p) => p,
            Self::Pinned(p) => p.as_ref(),
        }
    }
}

/// Per-`Pending` residency slot for evictable graphics pipelines.
pub(super) struct Track {
    resident: AtomicBool,
    common: AtomicBool,
    reloaded: AtomicBool,
    last_ms: AtomicU64,
    last_frame: AtomicU64,
    frames: AtomicU64,
    readers: RwLock<()>,
    host: Mutex<Option<Arc<HostPipeline>>>,
}

impl Default for Track {
    fn default() -> Self {
        Self::new()
    }
}

impl Track {
    pub(super) const fn new() -> Self {
        Self {
            resident: AtomicBool::new(false),
            common: AtomicBool::new(false),
            reloaded: AtomicBool::new(false),
            last_ms: AtomicU64::new(0),
            last_frame: AtomicU64::new(u64::MAX),
            frames: AtomicU64::new(0),
            readers: RwLock::new(()),
            host: Mutex::new(None),
        }
    }

    #[inline]
    pub(super) fn is_resident(&self) -> bool {
        self.resident.load(Acquire)
    }

    #[inline]
    pub(super) fn is_common(&self) -> bool {
        self.common.load(Relaxed)
    }

    pub(super) fn store(&self, host: HostPipeline, now_ms: u64) {
        let mut slot = self.host.lock().unwrap_or_else(|e| e.into_inner());
        let was_resident = self.resident.swap(true, Release);
        if !was_resident {
            RESIDENT.fetch_add(1, Relaxed);
        }
        if self.reloaded.swap(false, Relaxed) {
            note_reloaded();
        }
        self.last_ms.store(now_ms.max(1), Relaxed);
        *slot = Some(Arc::new(host));
    }

    #[inline]
    pub(super) fn acquire(&self, frame: u64, now_ms: u64) -> Option<Arc<HostPipeline>> {
        if !self.resident.load(Acquire) {
            return None;
        }
        let _guard = self.readers.read().unwrap_or_else(|e| e.into_inner());
        if !self.resident.load(Acquire) {
            return None;
        }
        self.last_ms.store(now_ms.max(1), Relaxed);
        if self.last_frame.load(Relaxed) != frame
            && self.last_frame.swap(frame, Relaxed) != frame
            && self.frames.fetch_add(1, Relaxed) + 1 >= COMMON_DRAW_FRAMES
        {
            self.common.store(true, Relaxed);
        }
        self.host.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    #[inline]
    pub(super) fn peek(&self) -> Option<Arc<HostPipeline>> {
        if !self.resident.load(Acquire) {
            return None;
        }
        let _guard = self.readers.read().unwrap_or_else(|e| e.into_inner());
        self.host.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Evicts the resident `Arc<HostPipeline>` if idle for at least `idle_ms`
    /// and never blocks active draw threads (`try_write`).
    pub(super) fn try_evict(
        &self,
        now_ms: u64,
        idle_ms: u64,
        mut on_evict: impl FnMut(),
    ) -> bool {
        if idle_ms == 0
            || self.common.load(Relaxed)
            || !self.resident.load(Acquire)
            || now_ms.saturating_sub(self.last_ms.load(Relaxed)) < idle_ms
        {
            return false;
        }
        let Ok(_exclusive) = self.readers.try_write() else {
            return false;
        };
        if self.common.load(Relaxed)
            || !self.resident.load(Acquire)
            || now_ms.saturating_sub(self.last_ms.load(Relaxed)) < idle_ms
        {
            return false;
        }
        let taken = {
            let mut slot = self.host.lock().unwrap_or_else(|e| e.into_inner());
            let taken = slot.take();
            if taken.is_some() {
                self.resident.store(false, Release);
                self.reloaded.store(true, Relaxed);
                on_evict();
            }
            taken
        };
        let Some(host) = taken else {
            return false;
        };
        RESIDENT.fetch_sub(1, Relaxed);
        EVICTED.fetch_add(1, Relaxed);
        drop(_exclusive);
        drop(host);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{COMMON_DRAW_FRAMES, Track, parse_evict_idle_ms};

    #[test]
    fn evict_idle_ms_parsing_respects_disable_and_clamps() {
        assert_eq!(parse_evict_idle_ms(None), 0);
        assert_eq!(parse_evict_idle_ms(Some("0")), 0);
        assert_eq!(parse_evict_idle_ms(Some(" off ")), 0);
        assert_eq!(parse_evict_idle_ms(Some("1000")), 5_000);
        assert_eq!(parse_evict_idle_ms(Some("45000")), 45_000);
    }

    #[test]
    fn common_threshold_constant_is_positive() {
        assert!(COMMON_DRAW_FRAMES >= 64);
    }

    #[test]
    fn track_defaults_unresident_and_ignores_early_eviction() {
        let mut called = false;
        let track = Track::new();
        assert!(!track.is_resident());
        assert!(track.peek().is_none());
        assert!(track.acquire(1, 100).is_none());
        assert!(!track.try_evict(100_000, 30_000, || called = true));
        assert!(!called);
    }
}
