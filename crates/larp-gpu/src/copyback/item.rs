// Adapted from kelvaroq (Copyright (C) 2026 the Kelvaroq contributors, GPL-3.0-or-later).
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use windows::Win32::Graphics::Direct3D12::{
    D3D12_RANGE, D3D12_SUBRESOURCE_FOOTPRINT, ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_B8G8R8A8_UNORM_SRGB, DXGI_FORMAT_R8G8B8A8_UNORM,
    DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Off,
    Trace,
    Wait,
}

fn mode_of(value: Option<&str>) -> Mode {
    match value.map(str::trim) {
        Some("0" | "off") => Mode::Off,
        Some("trace") => Mode::Trace,
        _ => Mode::Wait,
    }
}

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| mode_of(std::env::var("LARP_READBACK_ITEM_SYNC").ok().as_deref()))
}

pub(super) fn enabled() -> bool {
    mode() != Mode::Off
}

/// Waits for any pending GPU readback copy targeting `data` (a block returned by
/// `buffers::item_block`) before invoking `read`. For addresses that do not belong
/// to a tracked item block, executes `read` immediately without synchronization.
pub fn with_item_read<T>(data: usize, bytes: usize, read: impl FnOnce() -> T) -> Option<T> {
    if enabled()
        && let Some((item, size)) = super::buffers::item_visibility(data)
    {
        return item.read(bytes as u64 <= size, read);
    }
    Some(read())
}

#[derive(Default, Debug)]
struct State {
    pending: usize,
    ready: bool,
    failed: bool,
}

impl State {
    fn record(&mut self) {
        if self.pending == 0 {
            self.ready = false;
            self.failed = false;
        }
        self.pending += 1;
    }

    fn finish(&mut self, ran: bool, publish: impl FnOnce() -> bool) {
        self.pending -= 1;
        self.failed |= !ran;
        if self.pending == 0 {
            self.ready = !self.failed && publish();
        }
    }

    fn needs_wait(&self) -> bool {
        self.pending != 0 && !self.failed
    }
}

pub(crate) struct Visibility {
    id: u64,
    buffer: ID3D12Resource,
    footprint: D3D12_SUBRESOURCE_FOOTPRINT,
    rows: u32,
    row_bytes: u64,
    state: Mutex<State>,
    done: Condvar,
}

impl Visibility {
    pub(super) fn new(
        buffer: &ID3D12Resource,
        footprint: D3D12_SUBRESOURCE_FOOTPRINT,
        rows: u32,
        row_bytes: u64,
    ) -> Option<Arc<Self>> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        if !enabled() {
            return None;
        }
        let id = NEXT.fetch_add(1, Relaxed);
        tracing::debug!(
            item = id,
            width = footprint.Width,
            height = footprint.Height,
            format = footprint.Format.0,
            pitch = footprint.RowPitch,
            rows,
            row_bytes,
            "readback item allocated"
        );
        Some(Arc::new(Self {
            id,
            buffer: buffer.clone(),
            footprint,
            rows,
            row_bytes,
            state: Mutex::default(),
            done: Condvar::new(),
        }))
    }

    pub(super) fn record(self: Arc<Self>) -> Pending {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .record();
        Pending {
            item: self,
            finished: false,
        }
    }

    fn read<T>(&self, fits: bool, read: impl FnOnce() -> T) -> Option<T> {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let early = state.needs_wait();
        tracing::debug!(
            item = self.id,
            early,
            fits,
            ready = state.ready,
            "readback item CPU copy"
        );
        if mode() == Mode::Trace {
            drop(state);
            return Some(read());
        }
        if !fits {
            return None;
        }
        let (state, timeout) = self
            .done
            .wait_timeout_while(state, Duration::from_secs(2), |s| s.needs_wait())
            .unwrap_or_else(|e| e.into_inner());
        if !state.ready {
            tracing::warn!(
                item = self.id,
                timeout = timeout.timed_out(),
                ?state,
                "readback item unavailable"
            );
        }
        state.ready.then(read)
    }

    fn publish(&self) -> bool {
        if mode() == Mode::Trace {
            return true;
        }
        let pitch = self.footprint.RowPitch as usize;
        let bytes = pitch * self.rows as usize * self.footprint.Depth.max(1) as usize;
        let range = D3D12_RANGE {
            Begin: 0,
            End: bytes,
        };
        let mut data = std::ptr::null_mut();
        // SAFETY: readback buffer lives in Arc<Self>; range is within its mapped size.
        unsafe {
            if let Err(error) = self.buffer.Map(0, Some(&range), Some(&mut data)) {
                tracing::warn!(item = self.id, %error, "readback item map failed");
                return false;
            }
            if !data.is_null() {
                let rgba = matches!(
                    self.footprint.Format,
                    DXGI_FORMAT_R8G8B8A8_UNORM
                        | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB
                        | DXGI_FORMAT_B8G8R8A8_UNORM
                        | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
                );
                let image = std::slice::from_raw_parts(data.cast::<u8>(), bytes);
                let nonzero = has_payload(image, pitch, self.row_bytes as usize, rgba);
                tracing::debug!(item = self.id, nonzero, rgba, "readback item mapped");
            }
            self.buffer
                .Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
        }
        !data.is_null()
    }

    fn finish(&self, ran: bool) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.finish(ran, || self.publish());
        tracing::debug!(
            item = self.id,
            ran,
            ready = state.ready,
            "readback item retired"
        );
        self.done.notify_all();
    }
}

fn has_payload(bytes: &[u8], pitch: usize, row_bytes: usize, rgba: bool) -> bool {
    bytes.chunks_exact(pitch).any(|line| {
        let row = &line[..row_bytes.min(line.len())];
        if rgba {
            row.chunks_exact(4).any(|pixel| pixel[..3] != [0; 3])
        } else {
            row.iter().any(|&byte| byte != 0)
        }
    })
}

pub(crate) struct Pending {
    item: Arc<Visibility>,
    finished: bool,
}

impl Pending {
    #[allow(dead_code)]
    pub(crate) fn id(&self) -> u64 {
        self.item.id
    }

    pub(super) fn complete(mut self) {
        self.finished = true;
        self.item.finish(true);
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        if !self.finished {
            self.item.finish(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readback_item_sync_defaults_to_wait_unless_disabled() {
        assert_eq!(mode_of(None), Mode::Wait);
        assert_eq!(mode_of(Some("1")), Mode::Wait);
        assert_eq!(mode_of(Some("trace")), Mode::Trace);
        assert_eq!(mode_of(Some("0")), Mode::Off);
        assert_eq!(mode_of(Some("off")), Mode::Off);
    }
}
