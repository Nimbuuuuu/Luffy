use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D::{D3D_FEATURE_LEVEL_12_0, ID3DBlob};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{CreateEventW, GetCurrentProcess, WaitForSingleObject};
use windows::core::{Interface, PCWSTR};

pub struct GpuCtx {
    pub adapter: IDXGIAdapter3,
    pub adapter_name: String,
    pub driver_version: String,
    pub dedicated_vram_bytes: u64,
    pub device: ID3D12Device5,
    pub queue: ID3D12CommandQueue,
    pub allocator: ID3D12CommandAllocator,
    pub list: ID3D12GraphicsCommandList4,
    pub fence: ID3D12Fence,
    pub fence_event: HANDLE,
    pub fence_value: AtomicU64,
    pub raytracing_tier: i32,
    pub wave_lane_min: u32,
    pub sm_6_6: bool,
    pub dxc_path: PathBuf,
}

impl Drop for GpuCtx {
    fn drop(&mut self) {
        let _ = self.wait_idle();
        if !self.fence_event.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.fence_event);
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct MemorySnapshot {
    pub vram_budget_mb: f64,
    pub vram_used_mb: f64,
    pub shared_used_mb: f64,
    pub working_set_mb: f64,
    pub private_commit_mb: f64,
    pub sys_total_ram_mb: f64,
    pub sys_avail_ram_mb: f64,
    pub sys_commit_total_mb: f64,
    pub sys_commit_avail_mb: f64,
}

impl GpuCtx {
    pub fn new(enable_debug_layer: bool) -> Result<Self> {
        unsafe {
            let mut flags = DXGI_CREATE_FACTORY_FLAGS(0);
            if enable_debug_layer {
                let mut debug: Option<ID3D12Debug> = None;
                if D3D12GetDebugInterface(&mut debug).is_ok()
                    && let Some(dbg) = debug
                {
                    dbg.EnableDebugLayer();
                    if let Ok(dbg1) = dbg.cast::<ID3D12Debug1>() {
                        dbg1.SetEnableGPUBasedValidation(true);
                    }
                    flags = DXGI_CREATE_FACTORY_DEBUG;
                }
            }

            let factory: IDXGIFactory4 = CreateDXGIFactory2(flags)?;
            let mut chosen: Option<(IDXGIAdapter3, DXGI_ADAPTER_DESC1)> = None;
            let mut i = 0;
            while let Ok(a) = factory.EnumAdapters1(i) {
                i += 1;
                let desc = a.GetDesc1()?;
                if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                    continue;
                }
                let a3 = a.cast::<IDXGIAdapter3>()?;
                if desc.VendorId == 0x10DE {
                    chosen = Some((a3, desc));
                    break;
                }
                if chosen.is_none() {
                    chosen = Some((a3, desc));
                }
            }
            let (adapter, desc) = chosen.context("No hardware D3D12 adapter found")?;
            let adapter_name = String::from_utf16_lossy(
                &desc.Description[..desc
                    .Description
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(desc.Description.len())],
            );
            let driver_version = if let Ok(umd) = adapter.CheckInterfaceSupport(
                &windows::core::GUID::from_u128(0x9b7e4c0f_342c_4106_a19f_4f2704f689f0),
            ) {
                format!(
                    "{}.{}.{}.{}",
                    (umd >> 48) & 0xffff,
                    (umd >> 32) & 0xffff,
                    (umd >> 16) & 0xffff,
                    umd & 0xffff
                )
            } else {
                "unknown".to_owned()
            };

            let mut dev_opt: Option<ID3D12Device5> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut dev_opt)?;
            let device = dev_opt.context("D3D12CreateDevice returned null")?;

            let mut opts1 = D3D12_FEATURE_DATA_D3D12_OPTIONS1::default();
            device.CheckFeatureSupport(
                D3D12_FEATURE_D3D12_OPTIONS1,
                std::ptr::from_mut(&mut opts1).cast(),
                size_of::<D3D12_FEATURE_DATA_D3D12_OPTIONS1>() as u32,
            )?;

            let mut opts5 = D3D12_FEATURE_DATA_D3D12_OPTIONS5::default();
            device.CheckFeatureSupport(
                D3D12_FEATURE_D3D12_OPTIONS5,
                std::ptr::from_mut(&mut opts5).cast(),
                size_of::<D3D12_FEATURE_DATA_D3D12_OPTIONS5>() as u32,
            )?;

            let mut sm = D3D12_FEATURE_DATA_SHADER_MODEL {
                HighestShaderModel: D3D_SHADER_MODEL_6_6,
            };
            let sm_6_6 = device
                .CheckFeatureSupport(
                    D3D12_FEATURE_SHADER_MODEL,
                    std::ptr::from_mut(&mut sm).cast(),
                    size_of::<D3D12_FEATURE_DATA_SHADER_MODEL>() as u32,
                )
                .is_ok()
                && sm.HighestShaderModel.0 >= D3D_SHADER_MODEL_6_6.0;

            let qdesc = D3D12_COMMAND_QUEUE_DESC {
                Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                Priority: D3D12_COMMAND_QUEUE_PRIORITY_NORMAL.0,
                Flags: D3D12_COMMAND_QUEUE_FLAG_NONE,
                NodeMask: 0,
            };
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&qdesc)?;
            let allocator: ID3D12CommandAllocator =
                device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
            let list: ID3D12GraphicsCommandList4 = device.CreateCommandList(
                0,
                D3D12_COMMAND_LIST_TYPE_DIRECT,
                &allocator,
                None,
            )?;
            list.Close()?;

            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
            let fence_event = CreateEventW(None, false, false, PCWSTR::null())?;

            Ok(Self {
                adapter,
                adapter_name,
                driver_version,
                dedicated_vram_bytes: desc.DedicatedVideoMemory as u64,
                device,
                queue,
                allocator,
                list,
                fence,
                fence_event,
                fence_value: AtomicU64::new(0),
                raytracing_tier: opts5.RaytracingTier.0,
                wave_lane_min: opts1.WaveLaneCountMin,
                sm_6_6,
                dxc_path: find_dxc()?,
            })
        }
    }

    pub fn memory_snapshot(&self) -> Result<MemorySnapshot> {
        unsafe {
            let mut local = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            self.adapter
                .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut local)?;
            let mut non_local = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            self.adapter
                .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, &mut non_local)?;
            let mut pmc = PROCESS_MEMORY_COUNTERS_EX::default();
            pmc.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            GetProcessMemoryInfo(
                GetCurrentProcess(),
                (&mut pmc as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
                pmc.cb,
            )?;
            let mut ms = MEMORYSTATUSEX {
                dwLength: size_of::<MEMORYSTATUSEX>() as u32,
                ..Default::default()
            };
            GlobalMemoryStatusEx(&mut ms)?;
            let mb = |b: u64| b as f64 / (1024.0 * 1024.0);
            Ok(MemorySnapshot {
                vram_budget_mb: mb(local.Budget),
                vram_used_mb: mb(local.CurrentUsage),
                shared_used_mb: mb(non_local.CurrentUsage),
                working_set_mb: mb(pmc.WorkingSetSize as u64),
                private_commit_mb: mb(pmc.PrivateUsage as u64),
                sys_total_ram_mb: mb(ms.ullTotalPhys),
                sys_avail_ram_mb: mb(ms.ullAvailPhys),
                sys_commit_total_mb: mb(ms.ullTotalPageFile),
                sys_commit_avail_mb: mb(ms.ullAvailPageFile),
            })
        }
    }

    pub fn begin(&self) -> Result<()> {
        unsafe {
            self.allocator.Reset()?;
            self.list.Reset(&self.allocator, None)?;
        }
        Ok(())
    }

    pub fn submit_and_wait(&self) -> Result<u64> {
        unsafe {
            self.list.Close()?;
            let lists = [Some(self.list.cast::<ID3D12CommandList>()?)];
            self.queue.ExecuteCommandLists(&lists);
            self.wait_idle()
        }
    }

    pub fn wait_idle(&self) -> Result<u64> {
        let next = self.fence_value.fetch_add(1, Ordering::AcqRel) + 1;
        unsafe {
            self.queue.Signal(&self.fence, next)?;
            if self.fence.GetCompletedValue() < next {
                self.fence.SetEventOnCompletion(next, self.fence_event)?;
                if WaitForSingleObject(self.fence_event, 30_000) != WAIT_OBJECT_0 {
                    bail!("Timed out waiting for GPU fence {next}");
                }
            }
        }
        Ok(next)
    }

    pub fn compile_hlsl(&self, source: &str, profile: &str, extra_args: &[&str]) -> Result<Vec<u8>> {
        compile_hlsl_with(&self.dxc_path, source, profile, extra_args)
    }

    pub fn create_buffer(
        &self,
        bytes: u64,
        heap_type: D3D12_HEAP_TYPE,
        flags: D3D12_RESOURCE_FLAGS,
        state: D3D12_RESOURCE_STATES,
    ) -> Result<ID3D12Resource> {
        let heap = D3D12_HEAP_PROPERTIES {
            Type: heap_type,
            ..Default::default()
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: bytes.max(1),
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_UNKNOWN,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: flags,
            ..Default::default()
        };
        let mut res: Option<ID3D12Resource> = None;
        unsafe {
            self.device.CreateCommittedResource(
                &heap,
                D3D12_HEAP_FLAG_NONE,
                &desc,
                state,
                None,
                &mut res,
            )?;
        }
        res.context("CreateCommittedResource buffer returned None")
    }

    pub fn create_texture_2d(
        &self,
        width: u32,
        height: u32,
        array_size: u16,
        mip_levels: u16,
        format: DXGI_FORMAT,
        flags: D3D12_RESOURCE_FLAGS,
        state: D3D12_RESOURCE_STATES,
        clear: Option<&D3D12_CLEAR_VALUE>,
    ) -> Result<ID3D12Resource> {
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: width as u64,
            Height: height,
            DepthOrArraySize: array_size,
            MipLevels: mip_levels,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: flags,
            ..Default::default()
        };
        let mut res: Option<ID3D12Resource> = None;
        unsafe {
            self.device.CreateCommittedResource(
                &heap,
                D3D12_HEAP_FLAG_NONE,
                &desc,
                state,
                clear.map(|c| c as *const _),
                &mut res,
            )?;
        }
        res.context("CreateCommittedResource texture returned None")
    }

    pub fn create_descriptor_heap(
        &self,
        ty: D3D12_DESCRIPTOR_HEAP_TYPE,
        num: u32,
        shader_visible: bool,
    ) -> Result<ID3D12DescriptorHeap> {
        let desc = D3D12_DESCRIPTOR_HEAP_DESC {
            Type: ty,
            NumDescriptors: num,
            Flags: if shader_visible {
                D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE
            } else {
                D3D12_DESCRIPTOR_HEAP_FLAG_NONE
            },
            NodeMask: 0,
        };
        unsafe { Ok(self.device.CreateDescriptorHeap(&desc)?) }
    }

    pub fn create_root_sig(&self, desc: &D3D12_ROOT_SIGNATURE_DESC) -> Result<ID3D12RootSignature> {
        unsafe {
            let mut blob: Option<ID3DBlob> = None;
            let mut err: Option<ID3DBlob> = None;
            if let Err(e) = D3D12SerializeRootSignature(
                desc,
                D3D_ROOT_SIGNATURE_VERSION_1_0,
                &mut blob,
                Some(&mut err),
            ) {
                let msg = err
                    .map(|b| {
                        String::from_utf8_lossy(std::slice::from_raw_parts(
                            b.GetBufferPointer().cast::<u8>(),
                            b.GetBufferSize(),
                        ))
                        .into_owned()
                    })
                    .unwrap_or_default();
                bail!("SerializeRootSignature failed: {e}: {msg}");
            }
            let blob = blob.context("Missing root sig blob")?;
            let bytes =
                std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            Ok(self.device.CreateRootSignature(0, bytes)?)
        }
    }

    pub fn write_upload(&self, buf: &ID3D12Resource, bytes: &[u8]) -> Result<()> {
        unsafe {
            let mut ptr: *mut c_void = std::ptr::null_mut();
            buf.Map(0, None, Some(&mut ptr))?;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast(), bytes.len());
            buf.Unmap(0, None);
        }
        Ok(())
    }

    pub fn read_readback(&self, buf: &ID3D12Resource, len: usize) -> Result<Vec<u8>> {
        let mut out = vec![0u8; len];
        let range = D3D12_RANGE { Begin: 0, End: len };
        unsafe {
            let mut ptr: *mut c_void = std::ptr::null_mut();
            buf.Map(0, Some(&range), Some(&mut ptr))?;
            std::ptr::copy_nonoverlapping(ptr.cast::<u8>(), out.as_mut_ptr(), len);
            let empty = D3D12_RANGE { Begin: 0, End: 0 };
            buf.Unmap(0, Some(&empty));
        }
        Ok(out)
    }

    pub fn transition_barrier(
        res: &ID3D12Resource,
        before: D3D12_RESOURCE_STATES,
        after: D3D12_RESOURCE_STATES,
    ) -> D3D12_RESOURCE_BARRIER {
        let mut b = D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
            Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
            ..Default::default()
        };
        b.Anonymous.Transition = std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
            pResource: unsafe { std::mem::transmute_copy(res) },
            Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
            StateBefore: before,
            StateAfter: after,
        });
        b
    }

    pub fn uav_barrier(res: Option<&ID3D12Resource>) -> D3D12_RESOURCE_BARRIER {
        let mut b = D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
            Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
            ..Default::default()
        };
        b.Anonymous.UAV = std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER {
            pResource: match res {
                Some(r) => unsafe { std::mem::transmute_copy(r) },
                None => std::mem::ManuallyDrop::new(None),
            },
        });
        b
    }

    pub fn timestamp_frequency(&self) -> Result<u64> {
        unsafe { Ok(self.queue.GetTimestampFrequency()?) }
    }

    pub fn create_timestamp_query_heap(&self, count: u32) -> Result<ID3D12QueryHeap> {
        let desc = D3D12_QUERY_HEAP_DESC {
            Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
            Count: count,
            NodeMask: 0,
        };
        let mut heap: Option<ID3D12QueryHeap> = None;
        unsafe { self.device.CreateQueryHeap(&desc, &mut heap)? };
        heap.context("CreateQueryHeap returned null")
    }
}

pub fn find_dxc() -> Result<PathBuf> {
    if let Some(dxc) = std::env::var_os("DXC").filter(|v| !v.is_empty()) {
        let p = PathBuf::from(dxc);
        if p.is_file() {
            return Ok(p);
        }
    }
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut found: Vec<PathBuf> = std::fs::read_dir(kits)
        .into_iter()
        .flatten()
        .flatten()
        .map(|v| v.path().join("x64").join("dxc.exe"))
        .filter(|p| p.is_file())
        .collect();
    found.sort();
    if let Some(p) = found.pop() {
        return Ok(p);
    }
    Ok(PathBuf::from("dxc.exe"))
}

pub fn compile_hlsl_with(
    dxc_path: &Path,
    source: &str,
    profile: &str,
    extra_args: &[&str],
) -> Result<Vec<u8>> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!("luffy_gpu_check_{}_{}", std::process::id(), id));
    let src_path = tmp.with_extension("hlsl");
    let out_path = tmp.with_extension("dxil");
    std::fs::write(&src_path, source)?;
    let out = Command::new(dxc_path)
        .args(["-nologo", "-T", profile, "-E", "main", "-HV", "2021"])
        .args(extra_args)
        .arg(&src_path)
        .arg("-Fo")
        .arg(&out_path)
        .output()
        .with_context(|| format!("Failed to invoke dxc at {}", dxc_path.display()))?;
    let _ = std::fs::remove_file(&src_path);
    if !out.status.success() {
        let _ = std::fs::remove_file(&out_path);
        bail!(
            "DXC failed ({}):\n{}",
            profile,
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let bytes = std::fs::read(&out_path)?;
    let _ = std::fs::remove_file(&out_path);
    Ok(bytes)
}
