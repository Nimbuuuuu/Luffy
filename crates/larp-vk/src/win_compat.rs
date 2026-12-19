//! Windows x64 platform compatibility layer replacing PengVIn's `pengvin-linux`
//! and `pengvin-win32` primitives with native Win32 equivalents.

pub mod clock {
    use std::sync::OnceLock;
    use std::time::{Duration, Instant};

    static START: OnceLock<Instant> = OnceLock::new();

    #[inline]
    pub fn monotonic() -> Duration {
        START.get_or_init(Instant::now).elapsed()
    }

    #[inline]
    pub fn monotonic_ns() -> u64 {
        // Offset by 1000s so deadline subtractions (e.g. `monotonic_ns() - CLOSE_LIMIT_NS`)
        // never underflow right after process startup.
        1_000_000_000_000u64.saturating_add(monotonic().as_nanos() as u64)
    }

    #[cfg(windows)]
    #[inline]
    pub fn qpc() -> i64 {
        let mut count = 0i64;
        // SAFETY: valid mutable pointer to i64.
        unsafe {
            windows_sys::Win32::System::Performance::QueryPerformanceCounter(&mut count);
        }
        count
    }

    #[cfg(not(windows))]
    #[inline]
    pub fn qpc() -> i64 {
        monotonic_ns() as i64
    }

    #[cfg(windows)]
    pub fn thread_cpu_ns() -> Option<u64> {
        use windows_sys::Win32::Foundation::FILETIME;
        use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadTimes};
        let mut create = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let mut exit = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let mut kernel = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let mut user = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        // SAFETY: valid thread pseudo-handle and out FILETIME pointers.
        let ok = unsafe { GetThreadTimes(GetCurrentThread(), &mut create, &mut exit, &mut kernel, &mut user) };
        if ok == 0 {
            return None;
        }
        let k = ((kernel.dwHighDateTime as u64) << 32) | (kernel.dwLowDateTime as u64);
        let u = ((user.dwHighDateTime as u64) << 32) | (user.dwLowDateTime as u64);
        Some((k + u).saturating_mul(100))
    }

    #[cfg(windows)]
    pub fn process_cpu_ns() -> Option<u64> {
        use windows_sys::Win32::Foundation::FILETIME;
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
        let mut create = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let mut exit = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let mut kernel = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let mut user = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        // SAFETY: valid process pseudo-handle and out FILETIME pointers.
        let ok = unsafe { GetProcessTimes(GetCurrentProcess(), &mut create, &mut exit, &mut kernel, &mut user) };
        if ok == 0 {
            return None;
        }
        let k = ((kernel.dwHighDateTime as u64) << 32) | (kernel.dwLowDateTime as u64);
        let u = ((user.dwHighDateTime as u64) << 32) | (user.dwLowDateTime as u64);
        Some((k + u).saturating_mul(100))
    }
}

pub mod thread {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Class {
        Title { priority: i32 },
        TitleRecording,
        Present,
        Audio,
        Io,
        Compile,
        Background,
    }

    pub fn spawn<F, T>(
        _class: Class,
        name: &str,
        stack_size: usize,
        f: F,
    ) -> std::io::Result<std::thread::JoinHandle<T>>
    where
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        let mut builder = std::thread::Builder::new().name(name.to_owned());
        if stack_size > 0 {
            builder = builder.stack_size(stack_size);
        }
        builder.spawn(f)
    }

    pub fn lower_current(_nice: i32) -> i32 {
        0
    }

    pub fn current_class() -> Option<Class> {
        Some(Class::Background)
    }
}

pub mod drm {
    #[derive(Clone, Copy, Debug)]
    pub struct AmdgpuDeviceInfo {
        pub device_id: u32,
        pub family: u32,
        pub external_rev: u32,
        pub vram_size: u64,
    }

    pub fn amdgpu_device_info_at_pci(_pci: &str) -> Option<AmdgpuDeviceInfo> {
        None
    }
}

pub mod cpu {
    use std::fmt;
    use std::sync::OnceLock;

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
    pub struct CpuSet {
        bits: [u64; 16],
    }

    impl CpuSet {
        pub const fn new() -> Self {
            Self { bits: [0; 16] }
        }
        pub fn insert(&mut self, cpu: usize) {
            if cpu < 1024 {
                self.bits[cpu / 64] |= 1 << (cpu % 64);
            }
        }
        pub fn contains(&self, cpu: usize) -> bool {
            cpu < 1024 && ((self.bits[cpu / 64] >> (cpu % 64)) & 1) != 0
        }
        pub fn len(&self) -> usize {
            self.bits.iter().map(|w| w.count_ones() as usize).sum()
        }
        pub fn is_empty(&self) -> bool {
            self.bits.iter().all(|&w| w == 0)
        }
        pub fn and(&self, other: &Self) -> Self {
            let mut out = *self;
            for (a, b) in out.bits.iter_mut().zip(other.bits.iter()) {
                *a &= *b;
            }
            out
        }
        pub fn or(&self, other: &Self) -> Self {
            let mut out = *self;
            for (a, b) in out.bits.iter_mut().zip(other.bits.iter()) {
                *a |= *b;
            }
            out
        }
        pub fn without(&self, other: &Self) -> Self {
            let mut out = *self;
            for (a, b) in out.bits.iter_mut().zip(other.bits.iter()) {
                *a &= !*b;
            }
            out
        }
    }

    impl fmt::Display for CpuSet {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "{} cpus", self.len())
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Why {
        Topology,
        Default,
        TooSmall,
        Domain(usize),
        Domains { sim: usize, render: usize },
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Placement {
        pub why: Why,
        pub sim: CpuSet,
        pub render: CpuSet,
        pub workers: CpuSet,
    }

    impl Placement {
        pub fn partitioned(&self) -> bool {
            false
        }
        pub fn all(&self) -> CpuSet {
            allowed()
        }
    }

    #[derive(Clone, Debug, Default)]
    pub struct L3Domain {
        pub size: usize,
        pub cpus: CpuSet,
    }

    #[derive(Clone, Debug, Default)]
    pub struct CpuInfo {
        pub siblings: Vec<usize>,
    }

    #[derive(Clone, Debug, Default)]
    pub struct Topology {
        pub cores: usize,
        pub ccds: usize,
        pub l3: Vec<L3Domain>,
        pub cpus: Vec<CpuInfo>,
    }

    impl Topology {
        pub fn online(&self) -> CpuSet {
            allowed()
        }
        pub fn cores_in(&self, set: &CpuSet) -> usize {
            set.len()
        }
    }

    pub fn host() -> (&'static Topology, &'static Placement) {
        static TOPO: OnceLock<Topology> = OnceLock::new();
        static PLACE: OnceLock<Placement> = OnceLock::new();
        let topo = TOPO.get_or_init(|| {
            let cores = std::thread::available_parallelism().map(|v| v.get()).unwrap_or(1);
            Topology { cores, ccds: 1, l3: Vec::new(), cpus: Vec::new() }
        });
        let place = PLACE.get_or_init(|| {
            let all = allowed();
            Placement { why: Why::Default, sim: all, render: all, workers: all }
        });
        (topo, place)
    }

    pub fn pin_current(_set: &CpuSet) -> Result<(), std::io::Error> {
        Ok(())
    }

    pub fn allowed() -> CpuSet {
        let mut set = CpuSet::new();
        let n = std::thread::available_parallelism().map(|v| v.get()).unwrap_or(1).min(1024);
        for i in 0..n {
            set.insert(i);
        }
        set
    }
}

pub mod work_pool {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Condvar, LazyLock, Mutex};

    pub const MAX_THREADS: usize = 8;

    #[derive(Clone, Copy)]
    struct Task {
        invoke: unsafe fn(*const (), usize),
        data: *const (),
        active: usize,
    }

    unsafe impl Send for Task {}
    unsafe impl Sync for Task {}

    struct State {
        generation: u64,
        task: Option<Task>,
    }

    struct Shared {
        state: Mutex<State>,
        wake: Condvar,
        done: Condvar,
        remaining: AtomicUsize,
    }

    struct WorkPool {
        dispatch_lock: Mutex<()>,
        threads: usize,
        shared: &'static Shared,
    }

    impl WorkPool {
        fn new(name: &str) -> Self {
            let threads = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4)
                .clamp(1, MAX_THREADS);
            let shared: &'static Shared = Box::leak(Box::new(Shared {
                state: Mutex::new(State { generation: 0, task: None }),
                wake: Condvar::new(),
                done: Condvar::new(),
                remaining: AtomicUsize::new(0),
            }));
            for tid in 1..threads {
                let _ = std::thread::Builder::new()
                    .name(format!("{name}-{tid}"))
                    .spawn(move || {
                        let mut seen = 0u64;
                        loop {
                            let task = {
                                let mut g = shared.state.lock().unwrap_or_else(|e| e.into_inner());
                                while g.generation == seen || g.task.is_none() {
                                    g = shared.wake.wait(g).unwrap_or_else(|e| e.into_inner());
                                }
                                seen = g.generation;
                                g.task.unwrap()
                            };
                            if tid < task.active {
                                unsafe { (task.invoke)(task.data, tid) };
                            }
                            if shared.remaining.fetch_sub(1, Ordering::AcqRel) == 1 {
                                let _g = shared.state.lock().unwrap_or_else(|e| e.into_inner());
                                shared.done.notify_all();
                            }
                        }
                    });
            }
            Self { dispatch_lock: Mutex::new(()), threads, shared }
        }

        fn dispatch<F: Fn(usize) + Sync>(&self, active: usize, work: &F) {
            let active = active.clamp(1, self.threads);
            if active <= 1 {
                work(0);
                return;
            }
            unsafe fn invoke<F: Fn(usize) + Sync>(data: *const (), tid: usize) {
                let f = unsafe { &*data.cast::<F>() };
                f(tid);
            }
            let _guard = self.dispatch_lock.lock().unwrap_or_else(|e| e.into_inner());
            let task = Task {
                invoke: invoke::<F>,
                data: (work as *const F).cast(),
                active,
            };
            self.shared.remaining.store(self.threads - 1, Ordering::Release);
            {
                let mut g = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
                g.generation = g.generation.wrapping_add(1);
                g.task = Some(task);
                self.shared.wake.notify_all();
            }
            work(0);
            let mut g = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
            while self.shared.remaining.load(Ordering::Acquire) != 0 {
                g = self.shared.done.wait(g).unwrap_or_else(|e| e.into_inner());
            }
            g.task = None;
        }
    }

    pub fn dispatch<F: Fn(usize) + Sync>(active: usize, work: F) {
        static POOL: LazyLock<WorkPool> = LazyLock::new(|| WorkPool::new("larp-vk-work"));
        POOL.dispatch(active, &work);
    }

    pub fn run<F: Fn(usize) + Sync>(active: usize, work: F) {
        dispatch(active, work);
    }

    pub fn threads() -> usize {
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .clamp(1, MAX_THREADS)
    }
}

pub mod wait {
    use std::sync::{Condvar, Mutex};
    use std::time::Duration;

    #[derive(Debug)]
    pub struct Event {
        state: Mutex<bool>,
        cv: Condvar,
        manual: bool,
    }

    impl Event {
        pub const fn new(manual: bool, initial: bool) -> Self {
            Self {
                state: Mutex::new(initial),
                cv: Condvar::new(),
                manual,
            }
        }

        pub fn set(&self) {
            let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
            *g = true;
            if self.manual {
                self.cv.notify_all();
            } else {
                self.cv.notify_one();
            }
        }

        pub fn reset(&self) {
            let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
            *g = false;
        }

        pub fn wait(&self) {
            let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
            while !*g {
                g = self.cv.wait(g).unwrap_or_else(|e| e.into_inner());
            }
            if !self.manual {
                *g = false;
            }
        }

        pub fn wait_timeout(&self, timeout: Duration) -> bool {
            let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if !*g {
                let (ng, res) = self.cv.wait_timeout_while(g, timeout, |s| !*s).unwrap_or_else(|e| e.into_inner());
                g = ng;
                if res.timed_out() && !*g {
                    return false;
                }
            }
            if !self.manual {
                *g = false;
            }
            true
        }

        pub fn is_set(&self) -> bool {
            *self.state.lock().unwrap_or_else(|e| e.into_inner())
        }
    }

    #[cfg(windows)]
    #[inline]
    pub fn thread_id() -> u32 {
        // SAFETY: Win32 GetCurrentThreadId has no preconditions.
        unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }
    }

    #[cfg(not(windows))]
    #[inline]
    pub fn thread_id() -> u32 {
        0
    }
}

pub mod mem {
    use std::ops::Range;

    pub const PAGE: usize = 4096;
    pub const SPACE: Range<usize> = 0x0040_0000..0x20_0000_0000;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Kind {
        Ram,
        Card,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Access {
        None,
        ReadOnly,
        ReadWrite,
    }

    #[cfg(windows)]
    pub fn readable(addr: usize, len: usize) -> bool {
        use windows_sys::Win32::System::Memory::{
            MEMORY_BASIC_INFORMATION, MEM_COMMIT, PAGE_GUARD, PAGE_NOACCESS, VirtualQuery,
        };
        if len == 0 {
            return true;
        }
        let mut cur = addr;
        let end = match addr.checked_add(len) {
            Some(e) => e,
            None => return false,
        };
        while cur < end {
            let mut mbi: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
            let got = unsafe {
                VirtualQuery(
                    cur as *const core::ffi::c_void,
                    &mut mbi,
                    std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
                )
            };
            if got == 0 || mbi.State != MEM_COMMIT {
                return false;
            }
            if (mbi.Protect & (PAGE_NOACCESS | PAGE_GUARD)) != 0 {
                return false;
            }
            let region_end = (mbi.BaseAddress as usize).saturating_add(mbi.RegionSize);
            if region_end <= cur {
                return false;
            }
            cur = region_end;
        }
        true
    }

    #[cfg(not(windows))]
    pub fn readable(_addr: usize, _len: usize) -> bool {
        false
    }

    #[inline]
    pub fn shown_any(addr: usize, len: usize) -> bool {
        readable(addr, len)
    }

    #[inline]
    pub fn shown(addr: usize, len: usize) -> bool {
        readable(addr, len)
    }

    #[derive(Clone, Debug)]
    pub enum Source {
        Store { store: Store, offset: u64 },
        Other,
    }

    #[derive(Clone, Debug)]
    pub struct Row {
        pub range: Range<usize>,
        pub source: Source,
    }

    pub fn rows() -> Vec<Row> {
        #[cfg(windows)]
        {
            win_store::rows()
        }
        #[cfg(not(windows))]
        {
            Vec::new()
        }
    }

    pub struct Hold;
    pub fn hold(_range: Range<usize>) -> std::io::Result<Hold> {
        Ok(Hold)
    }

    pub fn window(store: Store) -> Option<usize> {
        #[cfg(windows)]
        {
            win_store::window(store)
        }
        #[cfg(not(windows))]
        {
            let _ = store;
            None
        }
    }

    pub fn unmap(addr: usize, len: usize) -> std::io::Result<()> {
        #[cfg(windows)]
        {
            win_store::unmap(addr, len)
        }
        #[cfg(not(windows))]
        {
            let _ = (addr, len);
            Ok(())
        }
    }

    pub fn map_unpublished(addr: usize, len: usize, store: Store, offset: u64, access: Access) -> std::io::Result<()> {
        #[cfg(windows)]
        {
            win_store::map_unpublished(addr, len, store, offset, access)
        }
        #[cfg(not(windows))]
        {
            let _ = (addr, len, store, offset, access);
            Ok(())
        }
    }

    pub fn record_external_view(addr: usize, len: usize, store: Store, offset: u64) {
        #[cfg(windows)]
        win_store::record_external_view(addr, len, store, offset);
        #[cfg(not(windows))]
        let _ = (addr, len, store, offset);
    }

    pub fn remove_external_view(addr: usize, len: usize) {
        #[cfg(windows)]
        win_store::remove_external_view(addr, len);
        #[cfg(not(windows))]
        let _ = (addr, len);
    }

    pub fn register_host_store(bytes: usize, grain: usize) -> std::io::Result<Store> {
        #[cfg(windows)]
        {
            win_store::register_host_store(bytes, grain)
        }
        #[cfg(not(windows))]
        {
            let _ = (bytes, grain);
            Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "host store unsupported"))
        }
    }

    #[derive(Clone, Debug, Default)]
    pub struct Info {
        pub state: u32,
        pub run: Range<usize>,
        pub source: Source,
    }

    impl Default for Source {
        fn default() -> Self {
            Self::Other
        }
    }

    impl Source {
        pub fn shown(&self) -> bool {
            false
        }
    }

    pub fn query(_addr: usize) -> Option<Info> {
        None
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Place {
        Ram,
        Card,
    }

    pub fn reserve(_len: usize, _place: Place, _owner: Owner) -> std::io::Result<Reservation> {
        Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "linux mem::reserve not used on Windows"))
    }
    pub fn ram(_bytes: usize) -> std::io::Result<Store> {
        Ok(Store(0))
    }
    pub fn map(addr: usize, len: usize, store: Store, offset: u64, access: Access) -> std::io::Result<()> {
        map_unpublished(addr, len, store, offset, access)
    }
    pub fn transact<F, R>(f: F) -> R
    where
        F: FnOnce(&mut Table) -> R,
    {
        let mut t = Table;
        f(&mut t)
    }
    pub fn commit(_addr: usize, _len: usize, _access: Access) -> std::io::Result<()> {
        Ok(())
    }
    #[derive(Clone, Debug)]
    pub enum Refused {
        NotReserved,
        Unreadable,
    }

    impl std::fmt::Display for Refused {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                Self::NotReserved => f.write_str("not reserved"),
                Self::Unreadable => f.write_str("unreadable title memory"),
            }
        }
    }

    pub fn read(addr: usize, out: &mut [u8]) -> Result<(), Refused> {
        if !readable(addr, out.len()) {
            return Err(Refused::Unreadable);
        }
        // SAFETY: `readable` verified `addr..addr + out.len()`.
        unsafe {
            std::ptr::copy_nonoverlapping(addr as *const u8, out.as_mut_ptr(), out.len());
        }
        Ok(())
    }

    pub fn read_words<T: Copy>(addr: usize, out: &mut [T]) -> Result<(), ()> {
        let byte_len = out.len().saturating_mul(size_of::<T>());
        if !readable(addr, byte_len) {
            return Err(());
        }
        // SAFETY: `readable` verified `addr..addr + byte_len` is committed and readable.
        unsafe {
            std::ptr::copy_nonoverlapping(addr as *const u8, out.as_mut_ptr().cast::<u8>(), byte_len);
        }
        Ok(())
    }

    pub fn read_slots32(base: usize, offsets: &[u32], out: &mut [u8]) -> Result<(), ()> {
        if offsets.is_empty() {
            return read_words(base, out);
        }
        let words = out.len() / 4;
        for (&off, chunk) in offsets.iter().take(words).zip(out.chunks_exact_mut(4)) {
            let addr = base.checked_add(off as usize).ok_or(())?;
            if !readable(addr, 4) {
                return Err(());
            }
            // SAFETY: `readable` verified 4 bytes at `addr`.
            let val = unsafe { std::ptr::read_unaligned(addr as *const [u8; 4]) };
            chunk.copy_from_slice(&val);
        }
        Ok(())
    }

    pub fn release(_addr: usize, _len: usize) -> std::io::Result<()> {
        Ok(())
    }

    #[inline]
    pub fn publish(_addr: usize, _len: usize) -> std::io::Result<()> {
        Ok(())
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
    pub enum Owner {
        Title,
        Runtime,
        Other(u64),
    }

    impl Owner {
        pub fn id(self) -> u64 {
            match self {
                Self::Title => 1,
                Self::Runtime => 2,
                Self::Other(id) => id,
            }
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
    pub struct Store(pub u64);

    pub struct Table;
    impl Table {
        pub fn store_generation() -> u64 {
            #[cfg(windows)]
            {
                win_store::generation()
            }
            #[cfg(not(windows))]
            {
                0
            }
        }
    }
    pub struct Pages {
        pub kind: Kind,
        pub fd: isize,
        pub ours: bool,
        pub bytes: usize,
        pub grain: usize,
        pub offsets: Vec<Option<u64>>,
        pub whole: bool,
        pub window: bool,
    }

    impl Default for Kind {
        fn default() -> Self {
            Self::Ram
        }
    }

    #[derive(Clone, Debug)]
    pub struct Reservation {
        pub base: usize,
        pub len: usize,
        pub range: Range<usize>,
        pub owner: Owner,
        pub shell: u64,
    }

    impl Reservation {
        pub fn range(&self) -> Range<usize> {
            self.base..self.base + self.len
        }
        pub fn contains(&self, addr: usize) -> bool {
            self.range().contains(&addr)
        }
        pub fn card(&self) -> bool {
            false
        }
    }

    pub fn reservation(_addr: usize) -> Option<Reservation> {
        None
    }

    pub struct Pin;

    pub fn pin(_va: usize, _total: usize, _access: Access) -> Result<Pin, Refused> {
        Ok(Pin)
    }

    pub fn store(pages: Pages) -> std::io::Result<Store> {
        #[cfg(windows)]
        {
            win_store::store(pages)
        }
        #[cfg(not(windows))]
        {
            Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                format!("non-Windows page store unsupported: bytes={}", pages.bytes),
            ))
        }
    }

    pub fn page_back(store: Store, page: usize, offset: u64) -> std::io::Result<()> {
        #[cfg(windows)]
        {
            win_store::page_back(store, page, offset)
        }
        #[cfg(not(windows))]
        {
            let _ = (store, page, offset);
            Ok(())
        }
    }

    pub fn page_gone(store: Store, page: usize) -> std::io::Result<()> {
        #[cfg(windows)]
        {
            win_store::page_gone(store, page)
        }
        #[cfg(not(windows))]
        {
            let _ = (store, page);
            Ok(())
        }
    }

    pub fn close(store: Store) -> std::io::Result<()> {
        #[cfg(windows)]
        {
            win_store::close(store)
        }
        #[cfg(not(windows))]
        {
            let _ = store;
            Ok(())
        }
    }

    #[cfg(windows)]
    mod win_store {
        use super::{Access, PAGE, Pages, Row, Source, Store};
        use std::collections::BTreeMap;
        use std::ffi::c_void;
        use std::io;
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::sync::{Mutex, OnceLock};
        use windows_sys::Win32::Foundation::{
            CloseHandle, DUPLICATE_SAME_ACCESS, DuplicateHandle, GetLastError, HANDLE,
        };
        use windows_sys::Win32::System::Memory::{
            FILE_MAP_ALL_ACCESS, MEMORY_BASIC_INFORMATION, MEMORY_MAPPED_VIEW_ADDRESS, MEM_COMMIT,
            MEM_FREE, MEM_PRIVATE, MEM_RELEASE, MEM_RESERVE, MapViewOfFile, MapViewOfFileEx,
            PAGE_NOACCESS, PAGE_READONLY, PAGE_READWRITE, UnmapViewOfFile, VirtualAlloc,
            VirtualFree, VirtualQuery,
        };
        use windows_sys::Win32::System::SystemInformation::{GetSystemInfo, SYSTEM_INFO};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;

        struct Stored {
            section: isize,
            pages: Pages,
            window_ptr: usize,
        }

        struct MappedView {
            len: usize,
            store: Store,
            offset: u64,
            restore_private: bool,
        }

        #[derive(Default)]
        struct State {
            stores: BTreeMap<u64, Stored>,
            next_id: u64,
            views: BTreeMap<usize, MappedView>,
        }

        static GENERATION: AtomicU64 = AtomicU64::new(1);

        fn state() -> &'static Mutex<State> {
            static STATE: OnceLock<Mutex<State>> = OnceLock::new();
            STATE.get_or_init(|| Mutex::new(State::default()))
        }

        fn allocation_granularity() -> usize {
            let mut info: SYSTEM_INFO = unsafe { std::mem::zeroed() };
            unsafe { GetSystemInfo(&mut info) };
            (info.dwAllocationGranularity as usize).max(65536)
        }

        fn last_err() -> io::Error {
            io::Error::from_raw_os_error(unsafe { GetLastError() } as i32)
        }

        pub fn generation() -> u64 {
            GENERATION.load(Ordering::Acquire)
        }

        pub fn rows() -> Vec<Row> {
            let guard = state().lock().unwrap_or_else(|e| e.into_inner());
            guard
                .views
                .iter()
                .map(|(&addr, view)| Row {
                    range: addr..addr + view.len,
                    source: Source::Store {
                        store: view.store,
                        offset: view.offset,
                    },
                })
                .collect()
        }

        fn contiguous_section_offset(pages: &Pages, offset: u64, len: usize) -> io::Result<u64> {
            let end = offset
                .checked_add(len as u64)
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "offset overflow"))?;
            if end > pages.bytes as u64 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "range exceeds store bytes",
                ));
            }
            let grain = pages.grain as u64;
            let first_page = (offset / grain) as usize;
            let last_page = ((end - 1) / grain) as usize;
            let base_sec = pages.offsets[first_page].ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "backing page not present")
            })?;
            for page in (first_page + 1)..=last_page {
                let expected = base_sec + ((page - first_page) as u64) * grain;
                if pages.offsets[page] != Some(expected) {
                    return Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        "non-contiguous section offsets",
                    ));
                }
            }
            Ok(base_sec + (offset % grain))
        }

        pub fn store(pages: Pages) -> io::Result<Store> {
            let count = pages.bytes.div_ceil(pages.grain.max(1));
            if pages.bytes == 0
                || !pages.bytes.is_multiple_of(PAGE)
                || !pages.grain.is_power_of_two()
                || pages.grain < PAGE
                || pages.offsets.len() != count
                || pages.fd == 0
                || pages.fd == -1
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(
                        "invalid Windows page store parameters: bytes={}, grain={}, fd={}",
                        pages.bytes, pages.grain, pages.fd
                    ),
                ));
            }

            let section = if pages.ours {
                pages.fd as HANDLE
            } else {
                let mut dup: HANDLE = std::ptr::null_mut();
                // SAFETY: duplicates the section handle for independent Store ownership.
                let ok = unsafe {
                    let proc = GetCurrentProcess();
                    DuplicateHandle(
                        proc,
                        pages.fd as HANDLE,
                        proc,
                        &mut dup,
                        0,
                        0,
                        DUPLICATE_SAME_ACCESS,
                    )
                };
                if ok == 0 || dup.is_null() {
                    return Err(last_err());
                }
                dup
            };

            let mut window_ptr = 0usize;
            if pages.window {
                let sec_off = match contiguous_section_offset(&pages, 0, pages.bytes) {
                    Ok(off) => off,
                    Err(e) => {
                        unsafe { CloseHandle(section) };
                        return Err(e);
                    }
                };
                // SAFETY: maps a contiguous window view of `section` at `sec_off`.
                let view = unsafe {
                    MapViewOfFile(
                        section,
                        FILE_MAP_ALL_ACCESS,
                        (sec_off >> 32) as u32,
                        sec_off as u32,
                        pages.bytes,
                    )
                };
                if view.Value.is_null() {
                    let err = last_err();
                    unsafe { CloseHandle(section) };
                    return Err(err);
                }
                // SAFETY: commits the window view's PTEs within the SEC_RESERVE section.
                if unsafe {
                    VirtualAlloc(view.Value, pages.bytes, MEM_COMMIT, PAGE_READWRITE)
                }
                .is_null()
                {
                    let err = last_err();
                    unsafe {
                        UnmapViewOfFile(view);
                        CloseHandle(section);
                    }
                    return Err(err);
                }
                window_ptr = view.Value as usize;
            }

            let mut guard = state().lock().unwrap_or_else(|e| e.into_inner());
            guard.next_id += 1;
            let id = guard.next_id;
            guard.stores.insert(
                id,
                Stored {
                    section: section as isize,
                    pages,
                    window_ptr,
                },
            );
            Ok(Store(id))
        }

        pub fn window(store: Store) -> Option<usize> {
            let guard = state().lock().unwrap_or_else(|e| e.into_inner());
            guard
                .stores
                .get(&store.0)
                .map(|s| s.window_ptr)
                .filter(|&w| w != 0)
        }

        pub fn page_back(store: Store, page: usize, offset: u64) -> io::Result<()> {
            let mut guard = state().lock().unwrap_or_else(|e| e.into_inner());
            let stored = guard
                .stores
                .get_mut(&store.0)
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "unknown store"))?;
            if page >= stored.pages.offsets.len() {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "page out of range"));
            }
            stored.pages.offsets[page] = Some(offset);
            Ok(())
        }

        pub fn page_gone(store: Store, page: usize) -> io::Result<()> {
            let mut guard = state().lock().unwrap_or_else(|e| e.into_inner());
            let stored = guard
                .stores
                .get_mut(&store.0)
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "unknown store"))?;
            if page >= stored.pages.offsets.len() {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "page out of range"));
            }
            stored.pages.offsets[page] = None;
            Ok(())
        }

        pub fn close(store: Store) -> io::Result<()> {
            let mut guard = state().lock().unwrap_or_else(|e| e.into_inner());
            if guard.views.values().any(|v| v.store == store) {
                return Err(io::Error::new(
                    io::ErrorKind::ResourceBusy,
                    "store still has mapped views",
                ));
            }
            let stored = guard
                .stores
                .remove(&store.0)
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "unknown store"))?;
            if stored.window_ptr != 0 {
                // SAFETY: window_ptr was returned by MapViewOfFile.
                unsafe {
                    UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                        Value: stored.window_ptr as *mut c_void,
                    });
                }
            }
            if stored.section != 0 {
                // SAFETY: section was opened/duplicated by store().
                unsafe { CloseHandle(stored.section as HANDLE) };
            }
            Ok(())
        }

        pub fn map_unpublished(
            addr: usize,
            len: usize,
            store: Store,
            offset: u64,
            access: Access,
        ) -> io::Result<()> {
            let grain = allocation_granularity();
            if len == 0
                || !addr.is_multiple_of(grain)
                || !len.is_multiple_of(PAGE)
                || addr.checked_add(len).is_none()
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("unaligned or invalid map range: addr={addr:#x}, len={len:#x}, grain={grain:#x}"),
                ));
            }

            let mut guard = state().lock().unwrap_or_else(|e| e.into_inner());
            let (section, sec_off) = {
                let stored = guard
                    .stores
                    .get(&store.0)
                    .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "unknown store"))?;
                let sec_off = contiguous_section_offset(&stored.pages, offset, len)?;
                (stored.section as HANDLE, sec_off)
            };

            if guard.views.contains_key(&addr) {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!("address {addr:#x} already has a mapped store view"),
                ));
            }

            let mut mbi: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
            let queried = unsafe {
                VirtualQuery(
                    addr as *const c_void,
                    &mut mbi,
                    std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
                )
            };
            if queried == 0 {
                return Err(last_err());
            }

            let mut restore_private = false;
            if mbi.State != MEM_FREE {
                if mbi.Type == MEM_PRIVATE
                    && mbi.AllocationBase as usize == addr
                    && mbi.RegionSize >= len
                    && (mbi.AllocationBase as usize + mbi.RegionSize) >= addr + len
                {
                    if unsafe { VirtualFree(addr as *mut c_void, 0, MEM_RELEASE) } == 0 {
                        return Err(last_err());
                    }
                    restore_private = true;
                } else {
                    return Err(io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        format!(
                            "target range {addr:#x}..{:#x} is not free (state={:#x}, type={:#x})",
                            addr + len,
                            mbi.State,
                            mbi.Type
                        ),
                    ));
                }
            }

            // SAFETY: target address is MEM_FREE and aligned to allocation granularity.
            let mapped = unsafe {
                MapViewOfFileEx(
                    section,
                    FILE_MAP_ALL_ACCESS,
                    (sec_off >> 32) as u32,
                    sec_off as u32,
                    len,
                    addr as *mut c_void,
                )
            };
            if mapped.Value.is_null() {
                let err = last_err();
                if restore_private {
                    unsafe { VirtualAlloc(addr as *const c_void, len, MEM_RESERVE, PAGE_NOACCESS) };
                }
                return Err(err);
            }

            let prot = match access {
                Access::None => None,
                Access::ReadOnly => Some(PAGE_READONLY),
                Access::ReadWrite => Some(PAGE_READWRITE),
            };
            if let Some(prot) = prot {
                if unsafe { VirtualAlloc(mapped.Value, len, MEM_COMMIT, prot) }.is_null() {
                    let err = last_err();
                    unsafe { UnmapViewOfFile(mapped) };
                    if restore_private {
                        unsafe {
                            VirtualAlloc(addr as *const c_void, len, MEM_RESERVE, PAGE_NOACCESS)
                        };
                    }
                    return Err(err);
                }
            }

            guard.views.insert(
                addr,
                MappedView {
                    len,
                    store,
                    offset,
                    restore_private,
                },
            );
            GENERATION.fetch_add(1, Ordering::Release);
            Ok(())
        }

        pub fn unmap(addr: usize, len: usize) -> io::Result<()> {
            let mut guard = state().lock().unwrap_or_else(|e| e.into_inner());
            let Some(view) = guard.views.remove(&addr) else {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("no mapped store view at {addr:#x}..{:#x}", addr + len),
                ));
            };
            if unsafe {
                UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                    Value: addr as *mut c_void,
                })
            } == 0
            {
                return Err(last_err());
            }
            if view.restore_private {
                unsafe {
                    VirtualAlloc(
                        addr as *const c_void,
                        view.len.max(len),
                        MEM_RESERVE,
                        PAGE_NOACCESS,
                    )
                };
            }
            GENERATION.fetch_add(1, Ordering::Release);
            Ok(())
        }

        pub fn record_external_view(addr: usize, len: usize, store: Store, offset: u64) {
            if len == 0 {
                return;
            }
            let mut guard = state().lock().unwrap_or_else(|e| e.into_inner());
            trim_views(&mut guard.views, addr, addr + len);
            guard.views.insert(
                addr,
                MappedView {
                    len,
                    store,
                    offset,
                    restore_private: false,
                },
            );
            GENERATION.fetch_add(1, Ordering::Release);
        }

        pub fn remove_external_view(addr: usize, len: usize) {
            if len == 0 {
                return;
            }
            let mut guard = state().lock().unwrap_or_else(|e| e.into_inner());
            trim_views(&mut guard.views, addr, addr + len);
            GENERATION.fetch_add(1, Ordering::Release);
        }

        pub fn register_host_store(bytes: usize, grain: usize) -> io::Result<Store> {
            let count = bytes.div_ceil(grain.max(1));
            if bytes == 0 || !bytes.is_multiple_of(PAGE) || !grain.is_power_of_two() || grain < PAGE {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid host store size"));
            }
            let pages = Pages {
                kind: super::Kind::Ram,
                fd: 0,
                ours: false,
                bytes,
                grain,
                offsets: (0..count).map(|i| Some((i * grain) as u64)).collect(),
                whole: false,
                window: false,
            };
            let mut guard = state().lock().unwrap_or_else(|e| e.into_inner());
            guard.next_id += 1;
            let id = guard.next_id;
            guard.stores.insert(
                id,
                Stored {
                    section: 0,
                    pages,
                    window_ptr: 0,
                },
            );
            Ok(Store(id))
        }

        fn trim_views(views: &mut BTreeMap<usize, MappedView>, from: usize, to: usize) {
            let overlapping: Vec<usize> = views
                .iter()
                .filter(|&(&a, v)| a < to && a + v.len > from)
                .map(|(&a, _)| a)
                .collect();
            for a in overlapping {
                if let Some(v) = views.remove(&a) {
                    let end = a + v.len;
                    if a < from {
                        views.insert(
                            a,
                            MappedView {
                                len: from - a,
                                store: v.store,
                                offset: v.offset,
                                restore_private: false,
                            },
                        );
                    }
                    if end > to {
                        views.insert(
                            to,
                            MappedView {
                                len: end - to,
                                store: v.store,
                                offset: v.offset + (to - a) as u64,
                                restore_private: false,
                            },
                        );
                    }
                }
            }
        }
    }

    #[cfg(all(test, windows))]
    mod tests {
        use super::*;
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::System::Memory::{
            CreateFileMappingW, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, SEC_RESERVE,
            VirtualAlloc, VirtualFree,
        };

        fn make_test_section(bytes: usize) -> isize {
            let h = unsafe {
                CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    std::ptr::null(),
                    PAGE_READWRITE | SEC_RESERVE,
                    (bytes as u64 >> 32) as u32,
                    bytes as u32,
                    std::ptr::null(),
                )
            };
            assert!(!h.is_null(), "CreateFileMappingW failed");
            h as isize
        }

        #[test]
        fn four_mib_pool_store_window_and_alias_roundtrip() {
            const FOUR_MIB: usize = 4 * 1024 * 1024;
            const TWO_MIB: usize = 2 * 1024 * 1024;
            const K64: usize = 64 * 1024;
            const MARK: u64 = 0x7061_6765_696e_706c;

            let sec = make_test_section(FOUR_MIB);
            let pages = Pages {
                kind: Kind::Ram,
                fd: sec,
                ours: false,
                bytes: FOUR_MIB,
                grain: TWO_MIB,
                offsets: vec![Some(0), Some(TWO_MIB as u64)],
                whole: false,
                window: true,
            };
            let s = store(pages).expect("4 MiB store must succeed");
            let cpu = window(s).expect("window must be mapped");
            assert_eq!(cpu % K64, 0);

            let at = unsafe {
                VirtualAlloc(std::ptr::null(), K64, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE)
            };
            assert!(!at.is_null());

            let offset = (TWO_MIB - K64) as u64;
            map_unpublished(at as usize, K64, s, offset, Access::ReadWrite)
                .expect("map_unpublished alias must succeed");

            // Cannot close while view is mapped.
            assert_eq!(close(s).unwrap_err().kind(), std::io::ErrorKind::ResourceBusy);
            // Overlapping map at same address fails.
            assert_eq!(
                map_unpublished(at as usize, K64, s, 0, Access::ReadWrite)
                    .unwrap_err()
                    .kind(),
                std::io::ErrorKind::AlreadyExists
            );

            // CPU write through window is visible at aliased address and vice versa.
            unsafe {
                ((cpu + offset as usize) as *mut u64).write_volatile(MARK);
                assert_eq!((at as *const u64).read_volatile(), MARK);
                (at as *mut u64).add(1).write_volatile(!MARK);
                assert_eq!(((cpu + offset as usize) as *const u64).add(1).read_volatile(), !MARK);
            }

            assert!(rows().iter().any(|r| r.range == (at as usize..at as usize + K64)));
            unmap(at as usize, K64).expect("unmap must succeed");

            // Remap after unmap must succeed.
            map_unpublished(at as usize, K64, s, 0, Access::ReadWrite).expect("remap must succeed");
            unmap(at as usize, K64).expect("second unmap must succeed");

            assert_ne!(unsafe { VirtualFree(at, 0, MEM_RELEASE) }, 0);
            close(s).expect("close after unmap must succeed");
            unsafe { CloseHandle(sec as _) };
        }

        #[test]
        fn rejects_invalid_store_and_unaligned_map() {
            let bad = Pages {
                kind: Kind::Ram,
                fd: 0,
                ours: false,
                bytes: 4 * 1024 * 1024,
                grain: 2 * 1024 * 1024,
                offsets: vec![Some(0), Some(2 * 1024 * 1024)],
                whole: false,
                window: true,
            };
            assert_eq!(store(bad).unwrap_err().kind(), std::io::ErrorKind::InvalidInput);

            let sec = make_test_section(2 * 1024 * 1024);
            let s = store(Pages {
                kind: Kind::Ram,
                fd: sec,
                ours: false,
                bytes: 2 * 1024 * 1024,
                grain: 2 * 1024 * 1024,
                offsets: vec![Some(0)],
                whole: false,
                window: false,
            })
            .expect("store");
            // Unaligned address (not 64 KiB aligned).
            assert_eq!(
                map_unpublished(0x1000, 4096, s, 0, Access::ReadWrite)
                    .unwrap_err()
                    .kind(),
                std::io::ErrorKind::InvalidInput
            );
            // Integer overflow.
            assert_eq!(
                map_unpublished(usize::MAX - 0xFFFF, 0x20000, s, 0, Access::ReadWrite)
                    .unwrap_err()
                    .kind(),
                std::io::ErrorKind::InvalidInput
            );
            close(s).expect("close");
            unsafe { CloseHandle(sec as _) };
        }
    }

    pub mod dirty {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Faults {
            Afforded,
            NotAfforded,
            Every,
        }

        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Method {
            Kernel,
            Faults,
        }

        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum Refusal {
            Asked,
            NotWatched,
            Kernel(i32),
            Router(String),
            NotAfforded { at: usize },
            Watched(Faults),
        }

        #[derive(Clone, Debug)]
        pub enum DrainItem {
            Ok { pages: Vec<usize>, every: bool },
            Fallback,
        }

        #[derive(Clone, Debug, Default)]
        pub struct DrainFound {
            pub pages: Vec<usize>,
            pub blind: u64,
        }

        pub struct Dirty;

        pub fn open(_va: usize, _len: usize) -> Dirty {
            Dirty
        }

        pub fn remapped(_va: usize, _len: usize) {}
        pub fn watches() -> u64 {
            0
        }
        pub fn maybe_written(_va: usize, _len: usize) -> bool {
            false
        }
        pub fn watch(_va: usize, _mode: Faults) -> Result<(), Refusal> {
            Ok(())
        }
        pub fn drain(_va: usize, _len: usize) -> Result<(DrainFound, bool), Refusal> {
            Ok((DrainFound::default(), false))
        }
        pub fn drain_many<F>(_spans: &[(usize, usize)], _keep: F) -> Vec<DrainItem>
        where
            F: FnMut(usize, u64) -> bool,
        {
            vec![DrainItem::Fallback; _spans.len()]
        }
        pub fn written(_va: usize, _len: usize) -> bool {
            false
        }

        impl Dirty {
            pub fn take(&self, _out: &mut Vec<usize>) -> Result<Method, Refusal> {
                Ok(Method::Kernel)
            }
        }
    }
}

pub mod window {
    use std::sync::atomic::{AtomicIsize, Ordering};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct NativeWindow {
        pub hwnd: isize,
        pub hinstance: isize,
    }

    static TITLE_HWND: AtomicIsize = AtomicIsize::new(0);
    static TITLE_HINSTANCE: AtomicIsize = AtomicIsize::new(0);

    pub fn set_title_window(hwnd: isize, hinstance: isize) {
        TITLE_HWND.store(hwnd, Ordering::Release);
        TITLE_HINSTANCE.store(hinstance, Ordering::Release);
    }

    pub fn title_window() -> Option<NativeWindow> {
        let hwnd = TITLE_HWND.load(Ordering::Acquire);
        if hwnd == 0 {
            return None;
        }
        let hinstance = TITLE_HINSTANCE.load(Ordering::Acquire);
        Some(NativeWindow { hwnd, hinstance })
    }

    #[cfg(windows)]
    pub fn ensure_title_window(width: u32, height: u32) -> Result<NativeWindow, String> {
        if let Some(win) = title_window() {
            return Ok(win);
        }
        let (tx, rx) = std::sync::mpsc::channel::<Result<NativeWindow, String>>();
        std::thread::Builder::new()
            .name("larp-vk-window".into())
            .spawn(move || {
                use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
                use windows_sys::Win32::Graphics::Gdi::{BLACK_BRUSH, GetStockObject};
                use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
                use windows_sys::Win32::UI::WindowsAndMessaging::{
                    AdjustWindowRect, CS_OWNDC, CreateWindowExW, DefWindowProcW,
                    DispatchMessageW, GetMessageW, IDC_ARROW, LoadCursorW, MSG,
                    PostQuitMessage, RegisterClassW, SW_SHOW, ShowWindow,
                    TranslateMessage, WM_DESTROY, WNDCLASSW, WS_OVERLAPPEDWINDOW,
                };

                unsafe extern "system" fn wnd_proc(
                    hwnd: *mut core::ffi::c_void,
                    msg: u32,
                    wparam: WPARAM,
                    lparam: LPARAM,
                ) -> LRESULT {
                    if msg == WM_DESTROY {
                        unsafe { PostQuitMessage(0) };
                        return 0;
                    }
                    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
                }

                let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
                let class_name: Vec<u16> = "LarpVkHostWindow\0".encode_utf16().collect();
                let wc = WNDCLASSW {
                    style: CS_OWNDC,
                    lpfnWndProc: Some(wnd_proc),
                    cbClsExtra: 0,
                    cbWndExtra: 0,
                    hInstance: hinstance,
                    hIcon: std::ptr::null_mut(),
                    hCursor: unsafe { LoadCursorW(std::ptr::null_mut(), IDC_ARROW) },
                    hbrBackground: unsafe { GetStockObject(BLACK_BRUSH) },
                    lpszMenuName: std::ptr::null(),
                    lpszClassName: class_name.as_ptr(),
                };
                unsafe { RegisterClassW(&wc) };

                let mut rect = windows_sys::Win32::Foundation::RECT {
                    left: 0,
                    top: 0,
                    right: width.max(1) as i32,
                    bottom: height.max(1) as i32,
                };
                unsafe { AdjustWindowRect(&mut rect, WS_OVERLAPPEDWINDOW, 0) };
                let title: Vec<u16> = "Luffy (Vulkan Experimental)\0".encode_utf16().collect();
                let hwnd = unsafe {
                    CreateWindowExW(
                        0,
                        class_name.as_ptr(),
                        title.as_ptr(),
                        WS_OVERLAPPEDWINDOW,
                        100,
                        100,
                        rect.right - rect.left,
                        rect.bottom - rect.top,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        hinstance,
                        std::ptr::null(),
                    )
                };
                if hwnd.is_null() {
                    let _ = tx.send(Err("CreateWindowExW failed for Vulkan host window".into()));
                    return;
                }
                unsafe { ShowWindow(hwnd, SW_SHOW) };
                let win = NativeWindow {
                    hwnd: hwnd as isize,
                    hinstance: hinstance as isize,
                };
                set_title_window(win.hwnd, win.hinstance);
                let _ = tx.send(Ok(win));

                let mut msg: MSG = unsafe { std::mem::zeroed() };
                while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
                    unsafe {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            })
            .map_err(|e| format!("spawning Vulkan window thread: {e}"))?;
        rx.recv()
            .map_err(|e| format!("waiting for Vulkan window creation: {e}"))?
    }

    #[cfg(windows)]
    pub fn client_size() -> Option<(u32, u32)> {
        use windows_sys::Win32::Foundation::RECT;
        use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;
        let win = title_window()?;
        let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        // SAFETY: valid HWND and out RECT pointer.
        if unsafe { GetClientRect(win.hwnd as _, &mut rect) } == 0 {
            return None;
        }
        let w = (rect.right - rect.left).max(1) as u32;
        let h = (rect.bottom - rect.top).max(1) as u32;
        Some((w, h))
    }

    #[cfg(not(windows))]
    pub fn client_size() -> Option<(u32, u32)> {
        None
    }

    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct Luminance {
        pub min: Option<f32>,
        pub max: Option<f32>,
        pub max_fall: Option<f32>,
        pub target_min: Option<f32>,
        pub target_max: Option<f32>,
        pub max_cll: Option<f32>,
        pub reference: Option<f32>,
        pub transfer: Option<u32>,
    }

    pub fn display_luminances() -> Result<Vec<(Luminance, String)>, String> {
        Err("HDR display luminance query not yet wired on Windows Vulkan".into())
    }

    pub fn with_probe_surface<R>(f: impl FnOnce(NativeWindow) -> R) -> Option<R> {
        title_window().map(f)
    }

    pub fn layered_ever_published() -> bool {
        false
    }

    pub fn layered_generation() -> u64 {
        0
    }

    #[derive(Clone, Debug, Default)]
    pub struct LayeredFrame {
        pub x: i32,
        pub y: i32,
        pub width: i32,
        pub height: i32,
        pub generation: u64,
        pub bgra: Vec<u8>,
    }

    pub fn layered_surfaces() -> Vec<(LayeredFrame, i32, i32)> {
        Vec::new()
    }

    pub fn size_line() -> Option<String> {
        client_size().map(|(w, h)| format!("asked={w}x{h} compositor={w}x{h} screen={w}x{h}"))
    }
}

pub mod sys {
    pub fn stack() -> Option<(usize, usize)> {
        None
    }

    pub fn exit_now(code: i32) -> ! {
        std::process::exit(code)
    }
}

pub mod title {
    pub trait Bits: Copy {
        fn as_bytes(&self) -> &[u8];
    }

    impl<T: Copy> Bits for T {
        fn as_bytes(&self) -> &[u8] {
            // SAFETY: T is Copy; byte view for title memory writes.
            unsafe { std::slice::from_raw_parts((self as *const T).cast::<u8>(), size_of::<T>()) }
        }
    }

    pub fn read<T: Copy>(addr: usize) -> Option<T> {
        if !crate::win_compat::mem::readable(addr, size_of::<T>()) {
            return None;
        }
        // SAFETY: `readable` verified `addr..addr + size_of::<T>()`.
        Some(unsafe { std::ptr::read_unaligned(addr as *const T) })
    }

    pub unsafe fn write_unchecked(addr: usize, bytes: &[u8]) -> Result<(), ()> {
        if !crate::win_compat::mem::readable(addr, bytes.len()) {
            return Err(());
        }
        // SAFETY: caller guarantees writable title memory.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), addr as *mut u8, bytes.len()) };
        Ok(())
    }
}
