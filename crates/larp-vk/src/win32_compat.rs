//! Compatibility shims for `crate::win32_compat::*` used by ported PengVIn modules.

pub mod winmem {
    pub use crate::win_compat::mem::*;

    #[cfg(windows)]
    pub use windows_sys::Win32::System::Memory::{
        GetWriteWatch, MEM_ADDRESS_REQUIREMENTS, MEM_COMMIT, MEM_DECOMMIT,
        MEM_EXTENDED_PARAMETER, MEM_PRESERVE_PLACEHOLDER, MEM_RELEASE, MEM_REPLACE_PLACEHOLDER,
        MEM_RESERVE, MEM_RESERVE_PLACEHOLDER, MemExtendedParameterAddressRequirements,
        PAGE_EXECUTE_READWRITE, PAGE_NOACCESS, PAGE_READONLY, PAGE_READWRITE, ResetWriteWatch,
        VIRTUAL_ALLOCATION_TYPE, VirtualAlloc, VirtualAlloc2, VirtualFree, VirtualProtect,
        VirtualQuery,
    };

    pub const MEM_WRITE_WATCH: u32 = 0x0020_0000;
    pub const MEM_COALESCE_PLACEHOLDERS: u32 = 0x0000_0001;
    pub const GRANULARITY: usize = 64 << 10;

    #[cfg(windows)]
    #[inline]
    pub unsafe fn GetCurrentProcess() -> *mut core::ffi::c_void {
        unsafe { windows_sys::Win32::System::Threading::GetCurrentProcess() }
    }

    #[cfg(not(windows))]
    #[inline]
    pub unsafe fn GetCurrentProcess() -> *mut core::ffi::c_void {
        core::ptr::null_mut()
    }
}
pub use crate::win_compat::window;

pub mod wayland {
    pub use crate::win_compat::window::Luminance;

    pub struct Display;
    impl Display {
        pub fn open() -> Result<Self, String> {
            Err("Wayland is not used on Windows".into())
        }
    }
}

pub mod vk_thunk {
    pub type PfnNativeGdpa = unsafe extern "system" fn(usize, *const core::ffi::c_char) -> *const core::ffi::c_void;

    pub fn set_dll_present_hook(_hook: Option<fn()>) {}

    pub fn dll_presents() -> u64 {
        0
    }

    pub fn device_proc_addr(native: PfnNativeGdpa) -> PfnNativeGdpa {
        native
    }
}

pub mod time {
    #[cfg(windows)]
    #[inline]
    pub unsafe fn QueryPerformanceCounter(lp_performance_count: *mut i64) -> i32 {
        unsafe { windows_sys::Win32::System::Performance::QueryPerformanceCounter(lp_performance_count) }
    }

    #[cfg(not(windows))]
    #[inline]
    pub unsafe fn QueryPerformanceCounter(lp_performance_count: *mut i64) -> i32 {
        unsafe { *lp_performance_count = crate::win_compat::clock::qpc() };
        1
    }
}

pub mod watch {
    pub fn title_watches_shell(_shell: u64) -> bool {
        false
    }
}

pub mod thread {
    pub fn description_for_tid(_tid: u32) -> Option<String> {
        None
    }

    pub fn spawn_with_teb<F, T>(
        class: crate::win_compat::thread::Class,
        name: &str,
        stack_size: usize,
        f: F,
    ) -> std::io::Result<std::thread::JoinHandle<Result<T, u32>>>
    where
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        crate::win_compat::thread::spawn(class, name, stack_size, move || Ok(f()))
    }
}

pub mod steam_overlay {
    pub fn answer_recording() {}
}
