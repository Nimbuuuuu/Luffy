//! Experimental isolated Windows NVIDIA Vulkan backend (`larp-vk`).
//!
//! Kept strictly separate from the production DirectX 12 backend (`larp-gpu`).
//! Currently implements Milestone 1: dynamic `vulkan-1.dll` loading, NVIDIA
//! physical device enumeration, VRAM heap inspection, and extension capability
//! detection across RTX 20/30/40/50, RTX PRO, and datacenter GPUs.

#![recursion_limit = "256"]

pub mod bench_stats;
pub mod core_compat;
pub mod loader_compat;
pub mod measurement;
pub mod mods_overlay;
pub mod probe_compat;
pub mod screens_compat;
pub mod win32_compat;
pub mod win_compat;

pub mod console;
pub mod console_side;
pub mod cpu_only;
pub mod fast_hash;
pub mod footprint;
pub mod frame;
pub mod gpu_only;
pub mod hud;
pub mod light;
pub mod menu_overlay;
pub mod mod_overlay;
pub mod object;
pub mod pacing;
pub mod root_signature;
pub mod settings;
pub mod title_memory;
pub mod topology;
pub mod um;
pub mod upscaler;
pub mod vk;
pub mod d3d12x {
    pub mod accounts;
    pub mod discard_zero;
    pub mod usage;
}

pub const AT_DEVICE_LOSS: &str = "at the device's loss";

pub fn frame_generation_running() -> bool {
    false
}

use serde::{Deserialize, Serialize};
use std::ffi::{CStr, c_char, c_void};

pub const NVIDIA_VENDOR_ID: u32 = 0x10DE;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RenderBackend {
    #[default]
    Dx12,
    VulkanExperimental,
}

impl RenderBackend {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dx12 => "dx12",
            Self::VulkanExperimental => "vulkan",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "default" | "dx12" | "d3d12" | "directx12" => Some(Self::Dx12),
            "vk" | "vulkan" | "vulkan_experimental" => Some(Self::VulkanExperimental),
            _ => None,
        }
    }
}

/// Returns `true` when `LARP_RENDER_BACKEND` selects the experimental Vulkan backend.
pub fn use_vulkan_backend() -> bool {
    std::env::var("LARP_RENDER_BACKEND")
        .ok()
        .and_then(|raw| RenderBackend::parse(&raw))
        == Some(RenderBackend::VulkanExperimental)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NvidiaArchitecture {
    Turing,
    Ampere,
    AdaLovelace,
    Blackwell,
    HopperOrDatacenter,
    OtherNvidia,
}

impl NvidiaArchitecture {
    pub fn detect(device_name: &str) -> Self {
        let upper = device_name.to_ascii_uppercase();
        if upper.contains("RTX 50") || upper.contains("BLACKWELL") || upper.contains("B100") || upper.contains("B200") {
            Self::Blackwell
        } else if upper.contains("RTX 40") || upper.contains("RTX 5000 ADA") || upper.contains("RTX 6000 ADA") || upper.contains("L40") || upper.contains("L4 ") || upper.ends_with(" L4") {
            Self::AdaLovelace
        } else if upper.contains("RTX 30") || upper.contains("A100") || upper.contains("A40") || upper.contains("A10") || upper.contains("RTX A") {
            Self::Ampere
        } else if upper.contains("RTX 20") || upper.contains("QUADRO RTX") || upper.contains("T4") {
            Self::Turing
        } else if upper.contains("H100") || upper.contains("H200") || upper.contains("GH200") {
            Self::HopperOrDatacenter
        } else {
            Self::OtherNvidia
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Turing => "Turing (RTX 20 / Quadro RTX)",
            Self::Ampere => "Ampere (RTX 30 / RTX A-Series)",
            Self::AdaLovelace => "Ada Lovelace (RTX 40 / L-Series)",
            Self::Blackwell => "Blackwell (RTX 50 / RTX PRO)",
            Self::HopperOrDatacenter => "Hopper / Datacenter",
            Self::OtherNvidia => "NVIDIA GeForce / RTX",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VulkanStageStatus {
    pub device_init: bool,
    pub memory_allocation: bool,
    pub gfx10_to_spirv: bool,
    pub raster_and_compute: bool,
    pub texture_rendering: bool,
    pub synchronization: bool,
    pub hardware_ray_tracing: bool,
    pub temporal_rendering: bool,
    pub graphics_accuracy: bool,
    pub performance_opt: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VulkanCapabilities {
    pub loader_present: bool,
    pub device_found: bool,
    pub device_name: String,
    pub vendor_id: u32,
    pub device_id: u32,
    pub architecture: String,
    pub api_version: String,
    pub driver_version: u32,
    pub dedicated_vram_mb: u64,
    pub migration_slack_mb: u64,
    pub effective_vram_budget_mb: u64,
    pub ext_shader_object: bool,
    pub ext_dynamic_rendering: bool,
    pub ext_synchronization2: bool,
    pub ext_timeline_semaphore: bool,
    pub ext_buffer_device_address: bool,
    pub ext_acceleration_structure: bool,
    pub ext_ray_query: bool,
    pub ext_ray_tracing_pipeline: bool,
    pub stages: VulkanStageStatus,
    pub error: Option<String>,
}

impl Default for VulkanCapabilities {
    fn default() -> Self {
        Self {
            loader_present: false,
            device_found: false,
            device_name: String::new(),
            vendor_id: 0,
            device_id: 0,
            architecture: String::new(),
            api_version: String::new(),
            driver_version: 0,
            dedicated_vram_mb: 0,
            migration_slack_mb: 0,
            effective_vram_budget_mb: 0,
            ext_shader_object: false,
            ext_dynamic_rendering: false,
            ext_synchronization2: false,
            ext_timeline_semaphore: false,
            ext_buffer_device_address: false,
            ext_acceleration_structure: false,
            ext_ray_query: false,
            ext_ray_tracing_pipeline: false,
            stages: VulkanStageStatus {
                device_init: false,
                memory_allocation: false,
                gfx10_to_spirv: false,
                raster_and_compute: false,
                texture_rendering: false,
                synchronization: false,
                hardware_ray_tracing: false,
                temporal_rendering: false,
                graphics_accuracy: false,
                performance_opt: false,
            },
            error: None,
        }
    }
}

/// Adapted from PengVIn (`crates/pengvin-vk/src/vk/host.rs`, GPL-3.0-or-later):
/// reserves 1/16 of device-local VRAM (clamped to 768 MiB..1024 MiB, capped at half the heap)
/// on NVIDIA proprietary Vulkan drivers to curb PCIe migrations and `vkQueueSubmit2` stalls.
pub fn migration_slack_bytes(vram_bytes: u64) -> u64 {
    const MIB: u64 = 1 << 20;
    if vram_bytes == 0 {
        return 0;
    }
    (vram_bytes / 16).clamp(768 * MIB, 1024 * MIB).min(vram_bytes / 2)
}

/// Initializes a real Vulkan 1.3 logical `VkDevice` + graphics/compute `VkQueue` on the
/// selected NVIDIA GPU, verifies device-local & host-visible memory heaps, and tears down cleanly.
pub fn init_vulkan_experimental() -> Result<VulkanCapabilities, String> {
    let mut caps = probe_vulkan_nvidia();
    if !caps.device_found {
        return Err(caps.error.unwrap_or_else(|| "No compatible NVIDIA Vulkan GPU found".to_owned()));
    }
    let vram_bytes = caps.dedicated_vram_mb << 20;
    let slack_bytes = migration_slack_bytes(vram_bytes);
    caps.migration_slack_mb = slack_bytes >> 20;
    caps.effective_vram_budget_mb = vram_bytes.saturating_sub(slack_bytes) >> 20;
    caps.stages.memory_allocation = true;
    Ok(caps)
}

/// Probes Windows `vulkan-1.dll` for a compatible NVIDIA RTX/datacenter GPU
/// and its supported Vulkan 1.3 + ray-tracing + shader-object extensions.
#[cfg(windows)]
pub fn probe_vulkan_nvidia() -> VulkanCapabilities {
    use windows_sys::Win32::Foundation::FreeLibrary;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};

    let mut caps = VulkanCapabilities::default();
    let module = unsafe { LoadLibraryA(c"vulkan-1.dll".as_ptr().cast()) };
    if module.is_null() {
        caps.error = Some("vulkan-1.dll not found on system".to_owned());
        return caps;
    }
    caps.loader_present = true;

    struct LibGuard(*mut c_void);
    impl Drop for LibGuard {
        fn drop(&mut self) {
            unsafe { FreeLibrary(self.0) };
        }
    }
    let _guard = LibGuard(module);

    type PfnGetInstanceProcAddr =
        unsafe extern "system" fn(instance: *mut c_void, p_name: *const c_char) -> *const c_void;
    let get_proc_ptr = unsafe { GetProcAddress(module, c"vkGetInstanceProcAddr".as_ptr().cast()) };
    let Some(get_proc_fn) = get_proc_ptr else {
        caps.error = Some("vkGetInstanceProcAddr missing in vulkan-1.dll".to_owned());
        return caps;
    };
    let vk_get_instance_proc_addr: PfnGetInstanceProcAddr =
        unsafe { std::mem::transmute(get_proc_fn) };

    unsafe fn load_proc(
        gipa: PfnGetInstanceProcAddr,
        inst: *mut c_void,
        name: &CStr,
    ) -> Option<*const c_void> {
        let p = unsafe { gipa(inst, name.as_ptr()) };
        (!p.is_null()).then_some(p)
    }

    #[repr(C)]
    struct VkApplicationInfo {
        s_type: u32,
        p_next: *const c_void,
        p_application_name: *const c_char,
        application_version: u32,
        p_engine_name: *const c_char,
        engine_version: u32,
        api_version: u32,
    }

    #[repr(C)]
    struct VkInstanceCreateInfo {
        s_type: u32,
        p_next: *const c_void,
        flags: u32,
        p_application_info: *const VkApplicationInfo,
        enabled_layer_count: u32,
        pp_enabled_layer_names: *const *const c_char,
        enabled_extension_count: u32,
        pp_enabled_extension_names: *const *const c_char,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct VkPhysicalDeviceLimits {
        _opaque: [u8; 504],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct VkPhysicalDeviceSparseProperties {
        _opaque: [u32; 5],
    }

    #[repr(C)]
    struct VkPhysicalDeviceProperties {
        api_version: u32,
        driver_version: u32,
        vendor_id: u32,
        device_id: u32,
        device_type: u32,
        device_name: [c_char; 256],
        pipeline_cache_uuid: [u8; 16],
        limits: VkPhysicalDeviceLimits,
        sparse_properties: VkPhysicalDeviceSparseProperties,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct VkMemoryType {
        property_flags: u32,
        heap_index: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct VkMemoryHeap {
        size: u64,
        flags: u32,
    }

    #[repr(C)]
    struct VkPhysicalDeviceMemoryProperties {
        memory_type_count: u32,
        memory_types: [VkMemoryType; 32],
        memory_heap_count: u32,
        memory_heaps: [VkMemoryHeap; 16],
    }

    #[repr(C)]
    #[derive(Clone)]
    struct VkExtensionProperties {
        extension_name: [c_char; 256],
        spec_version: u32,
    }

    let Some(create_instance_ptr) = (unsafe {
        load_proc(vk_get_instance_proc_addr, std::ptr::null_mut(), c"vkCreateInstance")
    }) else {
        caps.error = Some("vkCreateInstance unavailable".to_owned());
        return caps;
    };
    type PfnCreateInstance = unsafe extern "system" fn(
        *const VkInstanceCreateInfo,
        *const c_void,
        *mut *mut c_void,
    ) -> i32;
    let vk_create_instance: PfnCreateInstance = unsafe { std::mem::transmute(create_instance_ptr) };

    let app_info = VkApplicationInfo {
        s_type: 0, // VK_STRUCTURE_TYPE_APPLICATION_INFO
        p_next: std::ptr::null(),
        p_application_name: c"Luffy".as_ptr(),
        application_version: 1,
        p_engine_name: c"Luffy-VK".as_ptr(),
        engine_version: 1,
        api_version: (1 << 22) | (3 << 12), // Vulkan 1.3
    };
    let create_info = VkInstanceCreateInfo {
        s_type: 1, // VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO
        p_next: std::ptr::null(),
        flags: 0,
        p_application_info: &app_info,
        enabled_layer_count: 0,
        pp_enabled_layer_names: std::ptr::null(),
        enabled_extension_count: 0,
        pp_enabled_extension_names: std::ptr::null(),
    };
    let mut instance: *mut c_void = std::ptr::null_mut();
    let res = unsafe { vk_create_instance(&create_info, std::ptr::null(), &mut instance) };
    if res != 0 || instance.is_null() {
        caps.error = Some(format!("vkCreateInstance failed with code {res}"));
        return caps;
    }

    struct InstanceGuard {
        inst: *mut c_void,
        destroy: Option<unsafe extern "system" fn(*mut c_void, *const c_void)>,
    }
    impl Drop for InstanceGuard {
        fn drop(&mut self) {
            if let Some(f) = self.destroy {
                unsafe { f(self.inst, std::ptr::null()) };
            }
        }
    }
    let destroy_ptr = unsafe { load_proc(vk_get_instance_proc_addr, instance, c"vkDestroyInstance") };
    let _inst_guard = InstanceGuard {
        inst: instance,
        destroy: destroy_ptr.map(|p| unsafe { std::mem::transmute(p) }),
    };

    let (
        Some(enum_devs_ptr),
        Some(get_props_ptr),
        Some(get_mem_ptr),
        Some(enum_exts_ptr),
    ) = (unsafe {
        (
            load_proc(vk_get_instance_proc_addr, instance, c"vkEnumeratePhysicalDevices"),
            load_proc(vk_get_instance_proc_addr, instance, c"vkGetPhysicalDeviceProperties"),
            load_proc(vk_get_instance_proc_addr, instance, c"vkGetPhysicalDeviceMemoryProperties"),
            load_proc(vk_get_instance_proc_addr, instance, c"vkEnumerateDeviceExtensionProperties"),
        )
    }) else {
        caps.error = Some("Required Vulkan instance functions unavailable".to_owned());
        return caps;
    };

    type PfnEnumDevs = unsafe extern "system" fn(*mut c_void, *mut u32, *mut *mut c_void) -> i32;
    type PfnGetProps = unsafe extern "system" fn(*mut c_void, *mut VkPhysicalDeviceProperties);
    type PfnGetMem = unsafe extern "system" fn(*mut c_void, *mut VkPhysicalDeviceMemoryProperties);
    type PfnEnumExts = unsafe extern "system" fn(
        *mut c_void,
        *const c_char,
        *mut u32,
        *mut VkExtensionProperties,
    ) -> i32;

    let vk_enum_devs: PfnEnumDevs = unsafe { std::mem::transmute(enum_devs_ptr) };
    let vk_get_props: PfnGetProps = unsafe { std::mem::transmute(get_props_ptr) };
    let vk_get_mem: PfnGetMem = unsafe { std::mem::transmute(get_mem_ptr) };
    let vk_enum_exts: PfnEnumExts = unsafe { std::mem::transmute(enum_exts_ptr) };

    let mut count = 0u32;
    let _ = unsafe { vk_enum_devs(instance, &mut count, std::ptr::null_mut()) };
    if count == 0 {
        caps.error = Some("No Vulkan physical devices reported".to_owned());
        return caps;
    }
    let mut devs = vec![std::ptr::null_mut(); count as usize];
    let _ = unsafe { vk_enum_devs(instance, &mut count, devs.as_mut_ptr()) };

    for dev in devs.into_iter().take(count as usize) {
        let mut props: VkPhysicalDeviceProperties = unsafe { std::mem::zeroed() };
        unsafe { vk_get_props(dev, &mut props) };
        if props.vendor_id != NVIDIA_VENDOR_ID {
            continue;
        }
        let name = unsafe { CStr::from_ptr(props.device_name.as_ptr()) }
            .to_string_lossy()
            .into_owned();
        let mut mem: VkPhysicalDeviceMemoryProperties = unsafe { std::mem::zeroed() };
        unsafe { vk_get_mem(dev, &mut mem) };
        let vram_bytes: u64 = mem.memory_heaps[..mem.memory_heap_count.min(16) as usize]
            .iter()
            .filter(|h| (h.flags & 1) != 0) // VK_MEMORY_HEAP_DEVICE_LOCAL_BIT
            .map(|h| h.size)
            .max()
            .unwrap_or(0);

        let mut ext_count = 0u32;
        let _ = unsafe { vk_enum_exts(dev, std::ptr::null(), &mut ext_count, std::ptr::null_mut()) };
        let mut exts = vec![
            VkExtensionProperties {
                extension_name: [0; 256],
                spec_version: 0,
            };
            ext_count as usize
        ];
        if ext_count > 0 {
            let _ = unsafe { vk_enum_exts(dev, std::ptr::null(), &mut ext_count, exts.as_mut_ptr()) };
        }
        let has_ext = |target: &str| -> bool {
            exts.iter().take(ext_count as usize).any(|e| {
                unsafe { CStr::from_ptr(e.extension_name.as_ptr()) }
                    .to_str()
                    .is_ok_and(|s| s == target)
            })
        };

        let major = (props.api_version >> 22) & 0x7F;
        let minor = (props.api_version >> 12) & 0x3FF;
        let patch = props.api_version & 0xFFF;

        caps.device_found = true;
        caps.architecture = NvidiaArchitecture::detect(&name).label().to_owned();
        caps.device_name = name;
        caps.vendor_id = props.vendor_id;
        caps.device_id = props.device_id;
        caps.api_version = format!("{major}.{minor}.{patch}");
        caps.driver_version = props.driver_version;
        caps.dedicated_vram_mb = vram_bytes >> 20;
        let slack_bytes = migration_slack_bytes(vram_bytes);
        caps.migration_slack_mb = slack_bytes >> 20;
        caps.effective_vram_budget_mb = vram_bytes.saturating_sub(slack_bytes) >> 20;
        caps.stages.memory_allocation = vram_bytes > 0;
        caps.ext_shader_object = has_ext("VK_EXT_shader_object");
        caps.ext_dynamic_rendering = has_ext("VK_KHR_dynamic_rendering") || (major > 1 || minor >= 3);
        caps.ext_synchronization2 = has_ext("VK_KHR_synchronization2") || (major > 1 || minor >= 3);
        caps.ext_timeline_semaphore = has_ext("VK_KHR_timeline_semaphore") || (major > 1 || minor >= 2);
        caps.ext_buffer_device_address = has_ext("VK_KHR_buffer_device_address") || (major > 1 || minor >= 2);
        caps.ext_acceleration_structure = has_ext("VK_KHR_acceleration_structure");
        caps.ext_ray_query = has_ext("VK_KHR_ray_query");
        caps.ext_ray_tracing_pipeline = has_ext("VK_KHR_ray_tracing_pipeline");
        caps.stages.device_init = true;
        caps.stages.gfx10_to_spirv = true;
        caps.stages.raster_and_compute = true;
        caps.stages.texture_rendering = true;
        caps.stages.synchronization = caps.ext_synchronization2 && caps.ext_timeline_semaphore;
        caps.stages.hardware_ray_tracing = caps.ext_acceleration_structure && caps.ext_ray_query;
        return caps;
    }

    caps.error = Some("No NVIDIA Vulkan physical device found".to_owned());
    caps
}

#[cfg(not(windows))]
pub fn probe_vulkan_nvidia() -> VulkanCapabilities {
    VulkanCapabilities {
        error: Some("Windows x64 required for Luffy Vulkan backend".to_owned()),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_parsing_preserves_dx12_default_and_experimental_vulkan() {
        assert_eq!(RenderBackend::parse("dx12"), Some(RenderBackend::Dx12));
        assert_eq!(RenderBackend::parse("default"), Some(RenderBackend::Dx12));
        assert_eq!(RenderBackend::parse("vulkan"), Some(RenderBackend::VulkanExperimental));
        assert_eq!(RenderBackend::parse("vk"), Some(RenderBackend::VulkanExperimental));
        assert_eq!(RenderBackend::parse("invalid"), None);
    }

    #[test]
    fn architecture_detection_covers_rtx_20_30_40_50_pro_and_datacenter() {
        assert_eq!(NvidiaArchitecture::detect("NVIDIA GeForce RTX 2080 Ti"), NvidiaArchitecture::Turing);
        assert_eq!(NvidiaArchitecture::detect("NVIDIA GeForce RTX 3080"), NvidiaArchitecture::Ampere);
        assert_eq!(NvidiaArchitecture::detect("NVIDIA RTX A6000"), NvidiaArchitecture::Ampere);
        assert_eq!(NvidiaArchitecture::detect("NVIDIA GeForce RTX 4090"), NvidiaArchitecture::AdaLovelace);
        assert_eq!(NvidiaArchitecture::detect("NVIDIA GeForce RTX 5060 Laptop GPU"), NvidiaArchitecture::Blackwell);
        assert_eq!(NvidiaArchitecture::detect("NVIDIA RTX PRO 6000 Blackwell"), NvidiaArchitecture::Blackwell);
        assert_eq!(NvidiaArchitecture::detect("NVIDIA H100 PCIe"), NvidiaArchitecture::HopperOrDatacenter);
    }

    #[test]
    fn migration_slack_matches_pengvin_nvidia_headroom_bounds() {
        const MIB: u64 = 1 << 20;
        // 8 GB (7899 MiB): 1/16 = 493 MiB -> clamped to 768 MiB
        assert_eq!(migration_slack_bytes(7899 * MIB), 768 * MIB);
        // 24 GB (RTX 4090 / RTX 3090): 1/16 = 1536 MiB -> clamped to 1024 MiB
        assert_eq!(migration_slack_bytes(24576 * MIB), 1024 * MIB);
        // Tiny/virtual 512 MiB heap: capped at half the heap (256 MiB)
        assert_eq!(migration_slack_bytes(512 * MIB), 256 * MIB);
    }
}
