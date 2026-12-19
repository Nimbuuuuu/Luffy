//! Compatibility shims for `pengvin_loader::{resolution, frame_rate, script_hook, mods, keyboard_events}`.

pub mod resolution {
    use std::sync::atomic::{AtomicU32, Ordering};

    static RENDER_SCALE: AtomicU32 = AtomicU32::new(0);

    pub fn render_scale() -> Option<f32> {
        let bits = RENDER_SCALE.load(Ordering::Relaxed);
        (bits != 0).then(|| f32::from_bits(bits))
    }

    pub fn set_render_scale(scale: Option<f32>) {
        RENDER_SCALE.store(scale.map_or(0, f32::to_bits), Ordering::Relaxed);
    }

    pub fn listed_wide() -> Option<(u32, u32)> {
        None
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub enum Fsr4Preset {
        NativeAA,
        UltraQuality,
        #[default]
        Quality,
        Balanced,
        Performance,
        UltraPerformance,
    }
    impl Fsr4Preset {
        pub fn asked() -> Option<Self> {
            None
        }
    }
}

pub mod frame_rate {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Patched {
        pub fps: u32,
    }

    pub fn patched() -> Option<Patched> {
        None
    }

    pub fn asked_interval_ms() -> Option<f64> {
        None
    }
}

pub mod keyboard_events {
    use std::sync::atomic::AtomicBool;
    pub static IN_MENU: AtomicBool = AtomicBool::new(false);
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub struct TypingView {
        pub waiting: bool,
        pub typed: usize,
        pub word: &'static str,
        pub lowering: bool,
    }
    #[derive(Debug, Clone, PartialEq, Eq, Default)]
    pub struct PartialPressRow {
        pub label: &'static str,
        pub percent: u8,
        pub held: bool,
    }
    #[derive(Debug, Clone, PartialEq, Eq, Default)]
    pub struct PartialPressView {
        pub active: bool,
        pub waiting: bool,
        pub rows: Vec<PartialPressRow>,
        pub selected: usize,
    }
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Event {
        KeyDown(u32),
        KeyUp(u32),
    }
    pub fn drain() -> Vec<Event> {
        Vec::new()
    }
    pub fn take() -> Vec<Event> {
        Vec::new()
    }
    pub fn pop() -> Option<Event> {
        None
    }
    pub fn typing_view() -> Option<TypingView> {
        None
    }
    pub fn partial_press_view() -> Option<PartialPressView> {
        None
    }
}

pub mod script_hook {
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum BenchmarkAvailability {
        Unavailable(String),
        Available,
    }
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub enum BenchmarkOrigin {
        #[default]
        None,
        User,
        CommandLine,
        InGame,
        Landing,
    }
    impl BenchmarkOrigin {
        pub fn allows_exit(self) -> bool {
            !matches!(self, Self::Landing)
        }
    }
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub enum BenchmarkResultsAction {
        #[default]
        BackToGame,
        RunAgain,
        ExitTitle,
    }
    pub fn installed() -> bool {
        false
    }
    pub fn menu_open() -> bool {
        false
    }
    pub fn active() -> bool {
        false
    }
    pub fn benchmark_curtain_active() -> bool {
        false
    }
    pub fn benchmark_preparation_error() -> Option<std::sync::Arc<str>> {
        None
    }
    pub fn camera() -> Option<[[f32; 3]; 4]> {
        None
    }
}

pub mod mods {
    #[derive(Clone, Copy, Debug)]
    #[repr(C)]
    pub struct Utf8 {
        pub data: *const u8,
        pub len: usize,
    }
    impl Default for Utf8 {
        fn default() -> Self {
            Self { data: std::ptr::null(), len: 0 }
        }
    }
    impl Utf8 {
        pub const fn new(text: &str) -> Self {
            Self { data: text.as_ptr(), len: text.len() }
        }
        pub unsafe fn text(&self, limit: usize) -> Option<&str> {
            if self.len == 0 {
                return Some("");
            }
            if self.data.is_null() || self.len > limit {
                return None;
            }
            let bytes = unsafe { std::slice::from_raw_parts(self.data, self.len) };
            std::str::from_utf8(bytes).ok()
        }
    }
    pub use crate::mods_overlay::{MeshVertex, Overlay};
    #[derive(Debug, Clone, Default)]
    pub struct ModInfo {
        pub name: String,
    }
    pub fn loaded() -> Vec<ModInfo> {
        Vec::new()
    }
    pub fn has_overlay() -> bool {
        false
    }
    pub fn overlay(_o: &Overlay) {}
    pub fn text_scale(surface: &Overlay, size: f32) -> f32 {
        const MAX_TEXT_SCALE: f32 = 16.0;
        const TEXT_SAMPLE: &str = "The quick brown fox jumps over the lazy dog";
        const TEXT_SAMPLE_EM: f32 = 20.764;
        let want = TEXT_SAMPLE_EM * size * surface.height;
        let mut scale = (size * surface.height / 16.0).clamp(0.25, MAX_TEXT_SCALE);
        let mut best = (f32::INFINITY, scale);
        for _ in 0..4 {
            let mut width = 0.0;
            // SAFETY: `surface.measure` is valid for `surface.ctx` and a UTF-8 view of `TEXT_SAMPLE`.
            unsafe {
                (surface.measure)(
                    surface.ctx,
                    Utf8::new(TEXT_SAMPLE),
                    scale,
                    &mut width,
                    std::ptr::null_mut(),
                );
            }
            if !width.is_finite() || width <= 0.0 {
                break;
            }
            let miss = (width - want).abs();
            if miss < best.0 {
                best = (miss, scale);
            }
            scale = (scale * want / width).clamp(0.25, MAX_TEXT_SCALE);
        }
        best.1
    }
    pub mod api {
        pub mod events {
            #[repr(C)]
            #[derive(Debug, Clone, Copy, Default)]
            pub struct PreUpscaleFrame {
                pub size: u32,
                pub device: usize,
                pub physical_device: usize,
                pub get_device_proc_addr: Option<crate::vk::ffi::PFN_vkGetDeviceProcAddr>,
                pub cmd: usize,
                pub color_image: u64,
                pub color_width: u32,
                pub color_height: u32,
                pub depth_image: u64,
                pub motion_image: u64,
                pub output_image: u64,
            }
            pub type PreUpscaleHookFn = unsafe extern "C" fn(usize, *const PreUpscaleFrame);
        }
    }
}

pub use crate::screens_compat as screens;

pub mod route {
    pub mod scene {
        use std::path::PathBuf;
        pub struct Shots;
        impl Shots {
            pub fn wanted(&self) -> Option<(u64, PathBuf)> {
                None
            }
            pub fn taken(&self, _turn: u64, _res: Result<PathBuf, String>) {}
        }
        pub static PHOTOS: Shots = Shots;
        pub static SHOTS: Shots = Shots;
    }
}

pub mod rt_local_shadows {
    #[derive(Clone, Copy, Debug, Default)]
    pub struct Secondary {
        pub primary_map: usize,
        pub secondary_map: usize,
        pub secondary_atlas: usize,
    }
    #[derive(Clone, Copy, Debug, Default)]
    pub struct Ask {
        pub list: usize,
        pub packed: usize,
        pub target: usize,
        pub secondary: Option<Secondary>,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
    pub enum Recorded {
        #[default]
        Nothing,
        Unpacked,
        Composited,
    }
    pub fn ask() -> Ask {
        Ask::default()
    }
}

pub mod render_phases {
    use std::cell::Cell;
    thread_local! {
        static CUR: Cell<Option<u32>> = const { Cell::new(None) };
    }
    pub struct Scope(Option<u32>);
    impl Scope {
        pub fn enter(id: u32) -> Self {
            let prev = CUR.replace(Some(id));
            Self(prev)
        }
    }
    impl Drop for Scope {
        fn drop(&mut self) {
            CUR.set(self.0);
        }
    }
    pub fn name(id: u32) -> Option<&'static str> {
        let _ = id;
        None
    }
    pub fn current() -> Option<u32> {
        CUR.get()
    }
    pub fn lookup(table: &[(u32, &'static str)], id: u32) -> Option<&'static str> {
        table.iter().find(|&&(k, _)| k == id).map(|&(_, v)| v)
    }
}
