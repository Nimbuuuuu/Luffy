pub mod arena;
pub mod compose;
pub mod context;
pub mod descriptors;
pub mod directory;
pub mod feed;
pub mod ffi;
pub mod frame_pacer;
pub(crate) mod ftz_probe;
pub mod harness;
pub mod hdr_settings;
pub mod hdr_surface;
pub mod host;
pub mod image;
mod layout;
pub mod memory;
pub mod probe;
pub mod provider;
pub mod retile;
pub(crate) mod shown;
mod smem_shadow;
mod sparse_image;
pub mod swapchain;
pub mod texture_heap;

pub mod anti_lag {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum Mode {
        #[default]
        Off,
        On,
    }
    pub fn set_supported(_supported: bool) {}
    pub fn mode() -> Mode {
        Mode::Off
    }
    pub fn pacer_active() -> bool {
        false
    }
    pub fn input<T>(_frame: u64, _start: T) -> bool {
        false
    }
    pub fn offered() -> bool {
        false
    }
    pub fn leave() {}
    pub fn present(_frame: u64) {}
    pub fn present_done() {}
}

pub mod framegen {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum FrameGen {
        #[default]
        Off,
        Wanted,
        Paused,
        Served,
    }
    pub struct Shown<'a> {
        pub composer: Option<&'a super::Composer>,
        pub over: Option<super::compose::Over<'a>>,
        pub hud: crate::hud::HeldPanels,
        pub layered: Option<super::compose::PerfHud<'a>>,
        pub overlays: [Option<super::compose::PerfHud<'a>>; 2],
    }
    #[derive(Clone, Copy, Debug, Default)]
    pub struct BaseRate;
    impl BaseRate {
        pub fn sample(&mut self, _now: std::time::Instant, _present: bool) {}
        pub fn clear(&mut self) {}
        pub fn presented(&mut self, _now: std::time::Instant) -> Option<u64> {
            None
        }
    }
    #[derive(Clone, Copy, Debug, Default)]
    pub struct Swapchain;
    impl Swapchain {
        pub fn new() -> Self {
            Self
        }
        pub fn create(
            _ctx: &super::VkContext,
            _ci: &super::ffi::VkSwapchainCreateInfoKHR,
            _out: &mut super::ffi::VkSwapchainKHR,
            _pace: bool,
        ) -> Option<Result<Self, String>> {
            None
        }
        pub fn extent(&self) -> super::ffi::VkExtent2D {
            super::ffi::VkExtent2D { width: 0, height: 0 }
        }
        pub fn recreate(
            &mut self,
            _ctx: &super::VkContext,
            _ci: &super::ffi::VkSwapchainCreateInfoKHR,
            _out: &mut super::ffi::VkSwapchainKHR,
            _pace: bool,
        ) -> super::ffi::VkResult {
            super::ffi::VK_ERROR_INITIALIZATION_FAILED
        }
        pub fn destroy(self, _ctx: &super::VkContext, _sc: super::ffi::VkSwapchainKHR) {}
        pub fn get_images(&self) -> super::ffi::PFN_vkGetSwapchainImagesKHR {
            unreachable!("stub framegen::Swapchain")
        }
        pub fn set_hdr_metadata(
            &self,
            _device: super::ffi::VkDevice,
            _sc: super::ffi::VkSwapchainKHR,
            _meta: &super::ffi::VkHdrMetadataEXT,
        ) -> bool {
            false
        }
        pub fn acquire(&self) -> super::ffi::PFN_vkAcquireNextImageKHR {
            unreachable!("stub framegen::Swapchain")
        }
        pub fn configure(&mut self, _sc: super::ffi::VkSwapchainKHR) {}
        pub fn present(&self) -> super::ffi::PFN_vkQueuePresentKHR {
            unreachable!("stub framegen::Swapchain")
        }
        pub fn shows_over(&self) -> bool {
            false
        }
    }
    pub fn state() -> (FrameGen, u64) {
        (FrameGen::Off, 0)
    }
    pub fn effect_ready() -> bool {
        false
    }
    pub fn generated() -> u64 {
        0
    }
    pub fn provider() -> Option<String> {
        None
    }
    pub fn wanted() -> bool {
        false
    }
    pub fn device_made(_present: bool) {}
    pub fn holds_queue() -> bool {
        false
    }
    pub fn stands() -> bool {
        false
    }
    pub fn take_queue() {}
    pub fn release_queue() {}
    pub fn give_up(_reason: &str) {}
    pub fn presenting<R>(_shown: &Shown<'_>, f: impl FnOnce() -> R) -> R {
        f()
    }
    pub fn lending() -> bool {
        false
    }
    pub fn switch(_on: bool) {}
    pub fn can_stand() -> bool {
        false
    }
}

pub mod dlssg {
    pub const EXTENSIONS: &[&std::ffi::CStr] = &[];
    pub const COLOUR: i32 = 0;

    pub mod replay {
        pub fn active() -> bool {
            false
        }
        pub fn image_metrics_rgba(_a: &[u8], _b: &[u8]) -> (f64, f64, f64, f64) {
            (0.0, 0.0, 0.0, 0.0)
        }
        pub fn image_ssim_rgba(_a: &[u8], _b: &[u8]) -> (f64, f64, f64, f64) {
            (0.0, 0.0, 0.0, 0.0)
        }
    }

    pub struct OwnImage {
        pub image: super::ffi::VkImage,
        pub view: super::ffi::VkImageView,
        pub memory: super::ffi::VkDeviceMemory,
    }
    impl OwnImage {
        pub fn new(
            _ctx: &super::VkContext,
            _extent: super::ffi::VkExtent2D,
            _format: super::ffi::VkFormat,
            _usage: u32,
        ) -> Result<Self, super::VkError> {
            Err(super::VkError::Unsupported("dlssg OwnImage".into()))
        }
        pub fn destroy(self, _ctx: &super::VkContext) {}
    }
    pub fn barrier(
        _ctx: &super::VkContext,
        _cmd: super::ffi::VkCommandBuffer,
        _image: super::ffi::VkImage,
        _old: super::ffi::VkImageLayout,
        _new: super::ffi::VkImageLayout,
    ) {}
    pub fn image_barrier(
        _image: super::ffi::VkImage,
        _old: super::ffi::VkImageLayout,
        _new: super::ffi::VkImageLayout,
    ) {}

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum Mode {
        #[default]
        Off,
        Auto,
        On,
        Xefg,
        Apex,
        Fsr,
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum Asked {
        #[default]
        Off,
        On,
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum Shown {
        #[default]
        Off,
        On,
    }
    pub mod xefg {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub enum Asked {
            #[default]
            Off,
            On,
        }
        pub fn available() -> bool {
            false
        }
        pub fn supported() -> bool {
            false
        }
    }
    #[derive(Clone, Copy, Debug, Default)]
    pub struct Generation {
        pub ready: (super::ffi::VkSemaphore, u64),
        pub values: u64,
    }
    pub struct Generator;
    impl Generator {
        pub fn new(_ctx: &super::VkContext, _frames: usize) -> Option<Self> {
            None
        }
        pub fn extra_swapchain_images(&self) -> u32 {
            0
        }
        pub fn serving(&self) -> bool {
            false
        }
        pub fn flush(&self) -> bool {
            false
        }
        pub fn destroy(self) {}
        pub fn reserve(&mut self, _acquirable: usize) -> bool {
            false
        }
        pub fn take_wait_error(&self) -> Result<(), super::VkError> {
            Ok(())
        }
        pub fn begin(
            &mut self,
            _slot: usize,
            _title_frame: u64,
            _extent: super::ffi::VkExtent2D,
            _format: super::ffi::VkSurfaceFormatKHR,
        ) -> Option<Generation> {
            None
        }
        pub fn warming_up(&self, _gen: &Generation) -> bool {
            false
        }
        pub fn frames(&self) -> usize {
            0
        }
        pub fn acquire_semaphore(&self, _slot: usize, _k: usize) -> super::ffi::VkSemaphore {
            0
        }
        pub fn frame_counts(&self, _sc: super::ffi::VkSwapchainKHR) -> Option<(u64, u64)> {
            None
        }
        pub fn record(
            &mut self,
            _cmd: super::ffi::VkCommandBuffer,
            _slot: usize,
            _gen: Generation,
            _picture: super::ffi::VkImage,
            _targets: &[super::ffi::VkImage],
            _combine: Option<&dyn Fn(usize, super::ffi::VkImageView, f32)>,
        ) -> usize {
            0
        }
        pub fn next_signal(&mut self) -> (super::ffi::VkSemaphore, u64) {
            (0, 0)
        }
        pub fn present(
            &mut self,
            _sc: super::ffi::VkSwapchainKHR,
            _generated: &[(u32, super::ffi::VkSemaphore)],
            _made: usize,
            _real: (u32, super::ffi::VkSemaphore),
            _timing: (Option<u64>, bool),
            _batch_done: Option<(super::ffi::VkSemaphore, u64)>,
        ) -> super::ffi::VkResult {
            super::ffi::VK_ERROR_INITIALIZATION_FAILED
        }
        pub fn recorded(&mut self, _title_frame: u64, _values: Option<(u64, usize)>) {}
    }
    pub fn serving() -> bool {
        false
    }
    pub fn generated_frames() -> u64 {
        0
    }
    pub fn state() -> Option<(super::framegen::FrameGen, u64)> {
        None
    }
    pub fn current() -> Option<(Mode, u32)> {
        None
    }
    pub fn mode() -> Option<Mode> {
        None
    }
    pub fn instance_layer(_lib: &super::ffi::VulkanLibrary) -> Option<&'static std::ffi::CStr> {
        None
    }
    pub fn nv_unavailable(_msg: &str) {}
    pub fn provisioned() -> bool {
        false
    }
    pub fn device_made(_exts: bool) {}
    pub fn generating() -> bool {
        false
    }
    pub fn give_up(_reason: &str) {}
    pub fn apply_switch() -> bool {
        false
    }
    pub fn wanted() -> bool {
        false
    }
    pub fn refresh_slots() -> bool {
        false
    }
    pub fn enqueued(_key: usize, _cmds: &[super::ffi::VkCommandBuffer]) {}
    pub fn present_enqueued(_key: usize, _frame: u64) {}
    pub fn submitted(_cmds: &[super::ffi::VkCommandBuffer], _sent: (super::ffi::VkSemaphore, u64)) {}
    pub fn invert(_m: &[[f32; 4]; 4]) -> Option<[[f32; 4]; 4]> {
        None
    }
    pub fn view_to_world(_basis: &[[f32; 3]; 4], _origin: [f32; 3]) -> [[f32; 4]; 4] {
        [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ]
    }
    pub fn view_to_clip(_fov: f32, _aspect: f32, _near: f32, _far: f32, _inverted: bool, _infinite: bool) -> [[f32; 4]; 4] {
        [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ]
    }
}

pub mod mods_api {}

use std::fmt;
use std::sync::OnceLock;

pub use compose::{Composer, Plane};
pub use context::{VkBufferAlloc, VkContext, VkExtensions, VkQueueHandle};
pub use descriptors::{DescriptorExtractor, SamplerDesc};
pub use ffi::VkResult;
pub use hdr_settings::{HdrSettings, settings as hdr_settings};
pub use hdr_surface::probe_hdr10_surface;
pub use image::{
    FormatInfo, FormatSupport, NativeImage, NativeImageDesc, SharedMemoryHeap, dxgi_format_info,
    dxgi_format_info_for, dxgi_to_vk_format, dxgi_to_vk_format_for,
};
pub use retile::{
    ElementSize, GpuRetiler, RetileDim, RetileParams, cmd_transition_image, extract_flips_table,
    generate_retile_spirv,
};
pub use swapchain::SwapchainPresenter;

static PHYSICAL_DEVICE: OnceLock<fn(u32, u32, &str)> = OnceLock::new();

/// Reports the physical device the backend opens, for the benchmark to name the card the title ran on.
pub fn on_physical_device_selected(report: fn(u32, u32, &str)) {
    let _ = PHYSICAL_DEVICE.set(report);
}

pub(crate) fn report_physical_device(vendor: u32, device: u32, name: &str) {
    if let Some(report) = PHYSICAL_DEVICE.get() {
        report(vendor, device, name);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VkError {
    Loader(String),
    Vulkan(&'static str, VkResult),
    Unsupported(String),
    InvalidArgument(String),
}

impl VkError {
    #[inline]
    pub fn check(op: &'static str, result: VkResult) -> Result<(), Self> {
        if result == ffi::VK_SUCCESS {
            Ok(())
        } else {
            Err(Self::Vulkan(op, result))
        }
    }
}

impl fmt::Display for VkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Loader(msg) => write!(f, "Vulkan loader error: {msg}"),
            Self::Vulkan(op, code) => write!(f, "{op} failed with VkResult({code})"),
            Self::Unsupported(msg) => write!(f, "Vulkan unsupported: {msg}"),
            Self::InvalidArgument(msg) => write!(f, "Vulkan invalid argument: {msg}"),
        }
    }
}

impl std::error::Error for VkError {}

impl VkContext {
    #[inline]
    pub fn sampled_image_tsharp(
        &self,
        view: ffi::VkImageView,
        layout: ffi::VkImageLayout,
    ) -> [u32; 8] {
        self.descriptors().sampled_image_tsharp(view, layout)
    }

    #[inline]
    pub fn storage_image_tsharp(
        &self,
        view: ffi::VkImageView,
        layout: ffi::VkImageLayout,
    ) -> [u32; 8] {
        self.descriptors().storage_image_tsharp(view, layout)
    }

    #[inline]
    pub fn texel_buffer_tsharp(
        &self,
        va: u64,
        size: u64,
        format: ffi::VkFormat,
        is_storage: bool,
    ) -> [u32; 8] {
        self.descriptors()
            .texel_buffer_tsharp(va, size, format, is_storage)
    }

    #[inline]
    pub fn sampler_ssharp(&self, info: &SamplerDesc) -> Result<(ffi::VkSampler, [u32; 4]), VkError> {
        self.descriptors().sampler_ssharp(info)
    }
}
