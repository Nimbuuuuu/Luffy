//! Bounded off-submit worker thread for deferred `ID3D12CommandAllocator::Reset`
//! calls and retired COM/host resource drops (`LARP_RETIRE_OFF_SUBMIT`, default ON).
//!
//! Adapted from Kelvaroq `submission/retire.rs` (GPL-3.0-or-later): keeps driver
//! command-allocator resets and cascading COM `Release()` calls off the critical
//! submission/landing threads while bounding queued work to `QUEUE_CAP` items so
//! bursty frames spill inline rather than accumulating unbounded memory.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};

const QUEUE_CAP: usize = 1024;

type Job = Box<dyn FnOnce() + Send + 'static>;

#[derive(Default)]
struct State {
    queue: VecDeque<Job>,
    active: bool,
}

static STATE: Mutex<State> = Mutex::new(State { queue: VecDeque::new(), active: false });
static READY: Condvar = Condvar::new();
static IDLE: Condvar = Condvar::new();
static WORKER: OnceLock<bool> = OnceLock::new();
static SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);

static POSTED: AtomicU64 = AtomicU64::new(0);
static INLINE_OVERFLOW: AtomicU64 = AtomicU64::new(0);
static COMPLETED: AtomicU64 = AtomicU64::new(0);

/// Whether off-submit allocator resets and retired drops are enabled
/// (`LARP_RETIRE_OFF_SUBMIT`, default ON; set `0` or `off` to run inline).
#[inline]
pub(crate) fn off_submit() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    crate::perf_flags::env_bool(
        &ON,
        "LARP_RETIRE_OFF_SUBMIT",
        "off-submit allocator resets and retired drops",
    )
}

fn ensure_worker() -> bool {
    *WORKER.get_or_init(|| {
        match std::thread::Builder::new()
            .name("larp-retire".to_owned())
            .spawn(worker_loop)
        {
            Ok(_) => true,
            Err(e) => {
                tracing::warn!(error = %e, "retire: failed to spawn larp-retire worker; running inline");
                false
            }
        }
    })
}

fn worker_loop() {
    crate::host::background_thread(true);
    loop {
        let job = {
            let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
            while state.queue.is_empty() {
                state.active = false;
                IDLE.notify_all();
                state = READY.wait(state).unwrap_or_else(|e| e.into_inner());
            }
            state.active = true;
            state.queue.pop_front()
        };
        if let Some(job) = job {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
            COMPLETED.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Schedules `work` onto `larp-retire`, running inline when disabled, shutting
/// down, worker creation failed, or the bounded queue (`1024`) is saturated.
pub(crate) fn post(work: impl FnOnce() + Send + 'static) {
    if !off_submit() || SHUTTING_DOWN.load(Ordering::Acquire) || !ensure_worker() {
        work();
        return;
    }
    let job: Job = Box::new(work);
    let spilled = {
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        if state.queue.len() >= QUEUE_CAP {
            Some(job)
        } else {
            state.queue.push_back(job);
            POSTED.fetch_add(1, Ordering::Relaxed);
            READY.notify_one();
            None
        }
    };
    if let Some(inline_job) = spilled {
        INLINE_OVERFLOW.fetch_add(1, Ordering::Relaxed);
        inline_job();
    }
}

/// Waits until currently queued and active off-submit retire work completes.
#[allow(dead_code)]
pub(crate) fn drain() {
    if WORKER.get().copied() != Some(true) {
        return;
    }
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let _guard = IDLE
        .wait_while(state, |s| !s.queue.is_empty() || s.active)
        .unwrap_or_else(|e| e.into_inner());
}

/// Stops queueing new work during shutdown and flushes in-flight items.
#[allow(dead_code)]
pub(crate) fn shutdown() {
    SHUTTING_DOWN.store(true, Ordering::Release);
    drain();
}

#[allow(dead_code)]
pub(crate) fn stats() -> [u64; 3] {
    [
        POSTED.load(Ordering::Relaxed),
        INLINE_OVERFLOW.load(Ordering::Relaxed),
        COMPLETED.load(Ordering::Relaxed),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::Arc;

    #[test]
    fn posted_jobs_complete_and_drain_waits_for_them() {
        let done = Arc::new(AtomicUsize::new(0));
        for _ in 0..64 {
            let done = Arc::clone(&done);
            post(move || {
                done.fetch_add(1, Ordering::Relaxed);
            });
        }
        drain();
        assert_eq!(done.load(Ordering::Acquire), 64);
    }
}
