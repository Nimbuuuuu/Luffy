// Adapted from Kelvaroq (Copyright (C) 2026 the Kelvaroq contributors,
// GPL-3.0-or-later) for Luffy: isolates NVIDIA driver background shader threads
// (`D3D Background Thread*`) onto trailing logical cores at below-normal
// priority during gameplay so they do not contend with frame/subrender P-cores.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::Duration;
use windows_sys::Win32::System::SystemInformation::SYSTEM_CPU_SET_INFORMATION_0_0 as CpuSet;

const PREFIX: &str = "D3D Background Thread";
const PERIOD: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Low,
    Off,
}

fn mode_of(value: Option<&str>) -> Mode {
    match value.map(|v| v.trim().to_ascii_lowercase()) {
        Some(v) if v == "off" || v == "0" => Mode::Off,
        _ => Mode::Low,
    }
}

static BULK_ACTIVE: AtomicBool = AtomicBool::new(true);

pub(crate) fn set_bulk(bulk: bool) {
    BULK_ACTIVE.store(bulk, Relaxed);
}

fn policy_rule() -> Mode {
    static RULE: OnceLock<Mode> = OnceLock::new();
    *RULE.get_or_init(|| mode_of(std::env::var("LARP_DRIVER_BG_THREADS").ok().as_deref()))
}

fn active_mode() -> Mode {
    if BULK_ACTIVE.load(Relaxed) {
        Mode::Off
    } else {
        policy_rule()
    }
}

fn is_background(name: &str) -> bool {
    name.starts_with(PREFIX)
}

fn ours(entries: &[(u32, u32)], pid: u32) -> Vec<u32> {
    entries
        .iter()
        .filter(|&&(owner, _)| owner == pid)
        .map(|&(_, thread)| thread)
        .collect()
}

fn last_processors(mask: usize) -> Vec<u32> {
    let n = if mask.count_ones() >= 4 { 2 } else { 1 };
    (0..usize::BITS).rev().filter(|&i| mask & (1 << i) != 0).take(n).collect()
}

static SET: AtomicU64 = AtomicU64::new(0);

pub(crate) fn start() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let rule = policy_rule();
        let policy = if rule == Mode::Low { "low" } else { "off" };
        tracing::info!(
            "driver background settings: LARP_DRIVER_BG_THREADS={policy} \
             (isolates \"{PREFIX}*\" to trailing logical cores during gameplay)"
        );
        if rule == Mode::Off {
            return;
        }
        let made = std::thread::Builder::new()
            .name("larp-driver-threads".to_owned())
            .spawn(move || {
                let mut done: HashMap<u32, i32> = HashMap::new();
                loop {
                    let threads = our_threads();
                    if active_mode() == Mode::Low {
                        place(&mut done, &threads);
                    } else if !done.is_empty() {
                        give_back(&mut done);
                    }
                    std::thread::sleep(PERIOD);
                }
            });
        if let Err(error) = made {
            tracing::warn!(%error, "driver background threads: could not start monitor");
        }
    });
}

fn place(done: &mut HashMap<u32, i32>, threads: &[u32]) -> usize {
    done.retain(|t, _| threads.contains(t));
    let processors = last_processors(allowed_mask());
    let sets = cpu_set_ids(&processors);
    let mut now = 0;
    for &thread in threads {
        if done.contains_key(&thread) {
            continue;
        }
        if let Some(before) = set(thread, &sets) {
            done.insert(thread, before);
            now += 1;
        }
    }
    if now > 0 {
        let before = SET.fetch_add(now as u64, Relaxed);
        if before == 0 {
            tracing::info!(
                threads = now,
                processors = ?processors,
                "driver background threads: {now} thread(s) named \"{PREFIX} N\" set to below-normal \
                 priority on logical processors {processors:?} (LARP_DRIVER_BG_THREADS=off to disable)"
            );
        }
    }
    now
}

fn our_threads() -> Vec<u32> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    let mut entries = Vec::new();
    // SAFETY: local snapshot of process threads; handles and pointers are validated.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
            return Vec::new();
        }
        let mut entry = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..std::mem::zeroed()
        };
        let mut more = Thread32First(snapshot, &mut entry) != 0;
        while more {
            entries.push((entry.th32OwnerProcessID, entry.th32ThreadID));
            more = Thread32Next(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
        ours(&entries, GetCurrentProcessId())
    }
}

fn allowed_mask() -> usize {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessAffinityMask};
    let (mut process, mut system) = (0usize, 0usize);
    // SAFETY: querying our own process affinity mask.
    if unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut process, &mut system) } != 0 {
        process
    } else {
        0
    }
}

fn selected_id(processors: &[u32], set: &CpuSet) -> Option<u32> {
    (set.Group == 0 && processors.contains(&u32::from(set.LogicalProcessorIndex))).then_some(set.Id)
}

fn cpu_set_ids(processors: &[u32]) -> Vec<u32> {
    use windows_sys::Win32::System::SystemInformation::{
        CpuSetInformation, GetSystemCpuSetInformation, SYSTEM_CPU_SET_INFORMATION,
    };
    let mut length = 0u32;
    // SAFETY: queries required buffer size then populates SYSTEM_CPU_SET_INFORMATION entries.
    unsafe { GetSystemCpuSetInformation(std::ptr::null_mut(), 0, &mut length, std::ptr::null_mut(), 0) };
    if length == 0 {
        return Vec::new();
    }
    let mut buffer = vec![0u64; (length as usize).div_ceil(8)];
    // SAFETY: `buffer` has `length` bytes capacity.
    if unsafe {
        GetSystemCpuSetInformation(buffer.as_mut_ptr().cast(), length, &mut length, std::ptr::null_mut(), 0)
    } == 0
    {
        return Vec::new();
    }
    let bytes = buffer.as_ptr().cast::<u8>();
    let mut ids = Vec::new();
    let mut at = 0usize;
    while at + size_of::<u32>() * 2 <= length as usize {
        // SAFETY: advancing by entry.Size within `length`.
        let entry = unsafe { &*bytes.add(at).cast::<SYSTEM_CPU_SET_INFORMATION>() };
        if entry.Size == 0 {
            break;
        }
        if entry.Type == CpuSetInformation {
            // SAFETY: discriminated by entry.Type == CpuSetInformation.
            let set = unsafe { entry.Anonymous.CpuSet };
            if let Some(id) = selected_id(processors, &set) {
                ids.push(id);
            }
        }
        at += entry.Size as usize;
    }
    ids
}

fn set(thread: u32, sets: &[u32]) -> Option<i32> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        GetThreadPriority, OpenThread, SetThreadPriority, SetThreadSelectedCpuSets,
        THREAD_PRIORITY_BELOW_NORMAL, THREAD_PRIORITY_NORMAL, THREAD_QUERY_LIMITED_INFORMATION,
        THREAD_SET_LIMITED_INFORMATION,
    };
    // SAFETY: valid thread query/set access on an enumerated thread id; handle always closed.
    unsafe {
        let handle = OpenThread(THREAD_QUERY_LIMITED_INFORMATION | THREAD_SET_LIMITED_INFORMATION, 0, thread);
        if handle.is_null() {
            return None;
        }
        // Use BELOW_NORMAL (not IDLE) alongside CPU-set pinning so in-flight
        // CreateGraphicsPipelineState calls never suffer multi-second priority inversion.
        let before = is_background(&thread_name(handle)).then(|| match GetThreadPriority(handle) {
            i32::MAX => THREAD_PRIORITY_NORMAL,
            p => p,
        });
        if before.is_some() {
            SetThreadPriority(handle, THREAD_PRIORITY_BELOW_NORMAL);
            if !sets.is_empty() {
                SetThreadSelectedCpuSets(handle, sets.as_ptr(), sets.len() as u32);
            }
        }
        CloseHandle(handle);
        before
    }
}

fn give_back(done: &mut HashMap<u32, i32>) -> usize {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenThread, SetThreadPriority, SetThreadSelectedCpuSets, THREAD_SET_LIMITED_INFORMATION,
    };
    let mut given = 0;
    for (&thread, &before) in done.iter() {
        // SAFETY: restoring previously saved priority and clearing thread CPU sets.
        unsafe {
            let handle = OpenThread(THREAD_SET_LIMITED_INFORMATION, 0, thread);
            if handle.is_null() {
                continue;
            }
            SetThreadPriority(handle, before);
            SetThreadSelectedCpuSets(handle, std::ptr::null(), 0);
            CloseHandle(handle);
        }
        given += 1;
    }
    done.clear();
    given
}

unsafe fn thread_name(handle: windows_sys::Win32::Foundation::HANDLE) -> String {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::System::Threading::GetThreadDescription;
    let mut text: *mut u16 = std::ptr::null_mut();
    // SAFETY: caller ensures `handle` has THREAD_QUERY_LIMITED_INFORMATION; freed via LocalFree.
    unsafe {
        if GetThreadDescription(handle, &mut text) < 0 || text.is_null() {
            return String::new();
        }
        let mut n = 0;
        while *text.add(n) != 0 && n < 256 {
            n += 1;
        }
        let name = String::from_utf16_lossy(std::slice::from_raw_parts(text, n));
        LocalFree(text.cast());
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mode_and_trailing_logical_cores() {
        assert_eq!(mode_of(None), Mode::Low);
        assert_eq!(mode_of(Some("low")), Mode::Low);
        assert_eq!(mode_of(Some("off")), Mode::Off);
        assert_eq!(mode_of(Some("0")), Mode::Off);
        assert_eq!(last_processors(0b1111_1111), vec![7, 6]);
        assert_eq!(last_processors(0b111), vec![2]);
        assert!(is_background("D3D Background Thread 0"));
        assert!(!is_background("larp-list-0"));
        assert_eq!(ours(&[(10, 1), (20, 2), (10, 3)], 10), vec![1, 3]);
    }
}
