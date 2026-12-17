use anyhow::{Result, bail};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::d3d::GpuCtx;

#[repr(C)]
#[derive(Clone, Copy)]
struct DxRInstanceDesc {
    transform: [[f32; 4]; 3],
    instance_id_and_mask: u32,
    sbt_offset_and_flags: u32,
    acceleration_structure: u64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct RayTestResult {
    hit0_status: u32,
    hit0_t: f32,
    hit0_inst: u32,
    mask_miss_status: u32,
    mask_hit_status: u32,
    mask_hit_t: f32,
    shadow_occluded: u32,
    shadow_clear: u32,
    refl_dot: f32,
}

pub fn run_all(ctx: &GpuCtx) -> Result<()> {
    if ctx.raytracing_tier < D3D12_RAYTRACING_TIER_1_1.0 {
        bail!(
            "Hardware DXR Tier 1.1+ required, found tier {}",
            ctx.raytracing_tier
        );
    }

    // Two-triangle quad in XY plane at z=0: covers [0..2] x [0..2]
    let verts: [[f32; 3]; 6] = [
        [0.0, 0.0, 0.0],
        [2.0, 0.0, 0.0],
        [0.0, 2.0, 0.0],
        [2.0, 0.0, 0.0],
        [2.0, 2.0, 0.0],
        [0.0, 2.0, 0.0],
    ];
    let vbytes: &[u8] =
        unsafe { std::slice::from_raw_parts(verts.as_ptr().cast(), size_of_val(&verts)) };
    let vup = ctx.create_buffer(
        vbytes.len() as u64,
        D3D12_HEAP_TYPE_UPLOAD,
        D3D12_RESOURCE_FLAG_NONE,
        D3D12_RESOURCE_STATE_GENERIC_READ,
    )?;
    ctx.write_upload(&vup, vbytes)?;
    let vbuf = ctx.create_buffer(
        vbytes.len() as u64,
        D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_FLAG_NONE,
        D3D12_RESOURCE_STATE_COPY_DEST,
    )?;

    let geom = D3D12_RAYTRACING_GEOMETRY_DESC {
        Type: D3D12_RAYTRACING_GEOMETRY_TYPE_TRIANGLES,
        Flags: D3D12_RAYTRACING_GEOMETRY_FLAG_OPAQUE,
        Anonymous: D3D12_RAYTRACING_GEOMETRY_DESC_0 {
            Triangles: D3D12_RAYTRACING_GEOMETRY_TRIANGLES_DESC {
                Transform3x4: 0,
                IndexFormat: DXGI_FORMAT_UNKNOWN,
                VertexFormat: DXGI_FORMAT_R32G32B32_FLOAT,
                IndexCount: 0,
                VertexCount: 6,
                IndexBuffer: 0,
                VertexBuffer: D3D12_GPU_VIRTUAL_ADDRESS_AND_STRIDE {
                    StartAddress: unsafe { vbuf.GetGPUVirtualAddress() },
                    StrideInBytes: 12,
                },
            },
        },
    };

    let blas_inputs = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
        Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL,
        Flags: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_TRACE,
        NumDescs: 1,
        DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
        Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 {
            pGeometryDescs: &geom,
        },
    };
    let mut blas_info = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO::default();
    unsafe {
        ctx.device
            .GetRaytracingAccelerationStructurePrebuildInfo(&blas_inputs, &mut blas_info);
    }
    let blas = ctx.create_buffer(
        blas_info.ResultDataMaxSizeInBytes.max(256),
        D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE,
    )?;
    let blas_scratch = ctx.create_buffer(
        blas_info.ScratchDataSizeInBytes.max(256),
        D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        D3D12_RESOURCE_STATE_COMMON,
    )?;

    let blas_addr = unsafe { blas.GetGPUVirtualAddress() };
    let make_instances = |inst0_z: f32| -> [DxRInstanceDesc; 2] {
        [
            DxRInstanceDesc {
                transform: [
                    [1.0, 0.0, 0.0, 0.0],
                    [0.0, 1.0, 0.0, 0.0],
                    [0.0, 0.0, 1.0, inst0_z],
                ],
                instance_id_and_mask: (0x01u32 << 24) | 0u32,
                sbt_offset_and_flags: 0,
                acceleration_structure: blas_addr,
            },
            DxRInstanceDesc {
                transform: [
                    [1.0, 0.0, 0.0, 5.0],
                    [0.0, 1.0, 0.0, 0.0],
                    [0.0, 0.0, 1.0, 1.0],
                ],
                instance_id_and_mask: (0x02u32 << 24) | 1u32,
                sbt_offset_and_flags: 0,
                acceleration_structure: blas_addr,
            },
        ]
    };

    let inst_bytes = size_of::<[DxRInstanceDesc; 2]>() as u64;
    let inst_up = ctx.create_buffer(
        inst_bytes,
        D3D12_HEAP_TYPE_UPLOAD,
        D3D12_RESOURCE_FLAG_NONE,
        D3D12_RESOURCE_STATE_GENERIC_READ,
    )?;
    let init_inst = make_instances(2.0);
    ctx.write_upload(&inst_up, unsafe {
        std::slice::from_raw_parts(init_inst.as_ptr().cast(), inst_bytes as usize)
    })?;

    let mut tlas_inputs = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
        Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL,
        Flags: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_ALLOW_UPDATE
            | D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_TRACE,
        NumDescs: 2,
        DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
        Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 {
            InstanceDescs: unsafe { inst_up.GetGPUVirtualAddress() },
        },
    };
    let mut tlas_info = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO::default();
    unsafe {
        ctx.device
            .GetRaytracingAccelerationStructurePrebuildInfo(&tlas_inputs, &mut tlas_info);
    }
    let tlas = ctx.create_buffer(
        tlas_info.ResultDataMaxSizeInBytes.max(256),
        D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE,
    )?;
    let tlas_scratch = ctx.create_buffer(
        tlas_info
            .ScratchDataSizeInBytes
            .max(tlas_info.UpdateScratchDataSizeInBytes)
            .max(256),
        D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        D3D12_RESOURCE_STATE_COMMON,
    )?;

    let hlsl = r#"
RaytracingAccelerationStructure tlas : register(t0);
RWStructuredBuffer<uint> out_raw : register(u0);

struct Result {
    uint hit0_status;
    uint hit0_t_bits;
    uint hit0_inst;
    uint mask_miss_status;
    uint mask_hit_status;
    uint mask_hit_t_bits;
    uint shadow_occluded;
    uint shadow_clear;
    uint refl_dot_bits;
};

void store_result(Result r) {
    out_raw[0] = r.hit0_status;
    out_raw[1] = r.hit0_t_bits;
    out_raw[2] = r.hit0_inst;
    out_raw[3] = r.mask_miss_status;
    out_raw[4] = r.mask_hit_status;
    out_raw[5] = r.mask_hit_t_bits;
    out_raw[6] = r.shadow_occluded;
    out_raw[7] = r.shadow_clear;
    out_raw[8] = r.refl_dot_bits;
}

uint trace_hit(float3 orig, float3 dir, uint mask, out float out_t, out uint out_inst) {
    RayDesc ray;
    ray.Origin = orig;
    ray.Direction = normalize(dir);
    ray.TMin = 0.001f;
    ray.TMax = 100.0f;
    RayQuery<RAY_FLAG_NONE> q;
    q.TraceRayInline(tlas, RAY_FLAG_NONE, mask, ray);
    q.Proceed();
    if (q.CommittedStatus() == COMMITTED_TRIANGLE_HIT) {
        out_t = q.CommittedRayT();
        out_inst = q.CommittedInstanceID();
        return 1u;
    }
    out_t = -1.0f;
    out_inst = 0xffffffffu;
    return 0u;
}

[numthreads(1, 1, 1)]
void main() {
    Result r;
    float t;
    uint inst;

    // 1. Primary hit on Instance 0
    r.hit0_status = trace_hit(float3(0.5f, 0.5f, 0.0f), float3(0, 0, 1), 0x01u, t, inst);
    r.hit0_t_bits = asuint(t);
    r.hit0_inst = inst;

    // 2. Geometry mask isolation: Instance 1 (mask 0x02 at X=[5..7])
    r.mask_miss_status = trace_hit(float3(5.5f, 0.5f, 0.0f), float3(0, 0, 1), 0x01u, t, inst);
    r.mask_hit_status  = trace_hit(float3(5.5f, 0.5f, 0.0f), float3(0, 0, 1), 0x02u, t, inst);
    r.mask_hit_t_bits  = asuint(t);

    // 3. Shadow visibility checks
    r.shadow_occluded = trace_hit(float3(0.5f, 0.5f, 4.0f), float3(0, 0, -1), 0x01u, t, inst);
    r.shadow_clear    = trace_hit(float3(0.5f, 0.5f, 1.5f), float3(0, 0, -1), 0x01u, t, inst);

    // 4. Reflection direction check (45-deg incident against Z-normal surface)
    float3 refl = reflect(normalize(float3(0.0f, 1.0f, 1.0f)), float3(0.0f, 0.0f, -1.0f));
    r.refl_dot_bits = asuint(dot(refl, normalize(float3(0.0f, 1.0f, -1.0f))));

    store_result(r);
}
"#;
    let dxil = ctx.compile_hlsl(hlsl, "cs_6_6", &["-O3"])?;
    let ranges = [
        D3D12_DESCRIPTOR_RANGE {
            RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
            NumDescriptors: 1,
            BaseShaderRegister: 0,
            RegisterSpace: 0,
            OffsetInDescriptorsFromTableStart: 0,
        },
        D3D12_DESCRIPTOR_RANGE {
            RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
            NumDescriptors: 1,
            BaseShaderRegister: 0,
            RegisterSpace: 0,
            OffsetInDescriptorsFromTableStart: 1,
        },
    ];
    let param = D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                NumDescriptorRanges: ranges.len() as u32,
                pDescriptorRanges: ranges.as_ptr(),
            },
        },
    };
    let root = ctx.create_root_sig(&D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: 1,
        pParameters: &param,
        ..Default::default()
    })?;
    let pso: ID3D12PipelineState = unsafe {
        ctx.device
            .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE {
                    pShaderBytecode: dxil.as_ptr().cast(),
                    BytecodeLength: dxil.len(),
                },
                ..Default::default()
            })?
    };

    let out_buf = ctx.create_buffer(
        size_of::<RayTestResult>() as u64,
        D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
    )?;
    let rb = ctx.create_buffer(
        size_of::<RayTestResult>() as u64,
        D3D12_HEAP_TYPE_READBACK,
        D3D12_RESOURCE_FLAG_NONE,
        D3D12_RESOURCE_STATE_COPY_DEST,
    )?;

    let heap = ctx.create_descriptor_heap(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 2, true)?;
    let inc = unsafe {
        ctx.device
            .GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV)
    };
    let cpu0 = unsafe { heap.GetCPUDescriptorHandleForHeapStart() };
    unsafe {
        ctx.device.CreateShaderResourceView(
            None,
            Some(&D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: DXGI_FORMAT_UNKNOWN,
                ViewDimension: D3D12_SRV_DIMENSION_RAYTRACING_ACCELERATION_STRUCTURE,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    RaytracingAccelerationStructure: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_SRV {
                        Location: tlas.GetGPUVirtualAddress(),
                    },
                },
            }),
            cpu0,
        );
        ctx.device.CreateUnorderedAccessView(
            &out_buf,
            None,
            Some(&D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: DXGI_FORMAT_UNKNOWN,
                ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
                Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                    Buffer: D3D12_BUFFER_UAV {
                        FirstElement: 0,
                        NumElements: 9,
                        StructureByteStride: 4,
                        ..Default::default()
                    },
                },
            }),
            D3D12_CPU_DESCRIPTOR_HANDLE {
                ptr: cpu0.ptr + inc as usize,
            },
        );
    }

    // Build BLAS + TLAS + dispatch RayQuery
    ctx.begin()?;
    unsafe {
        ctx.list.CopyResource(&vbuf, &vup);
        ctx.list.ResourceBarrier(&[GpuCtx::transition_barrier(
            &vbuf,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
        )]);
        ctx.list.BuildRaytracingAccelerationStructure(
            &D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
                DestAccelerationStructureData: blas_addr,
                Inputs: blas_inputs,
                SourceAccelerationStructureData: 0,
                ScratchAccelerationStructureData: blas_scratch.GetGPUVirtualAddress(),
            },
            None,
        );
        ctx.list.ResourceBarrier(&[GpuCtx::uav_barrier(Some(&blas))]);
        ctx.list.BuildRaytracingAccelerationStructure(
            &D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
                DestAccelerationStructureData: tlas.GetGPUVirtualAddress(),
                Inputs: tlas_inputs,
                SourceAccelerationStructureData: 0,
                ScratchAccelerationStructureData: tlas_scratch.GetGPUVirtualAddress(),
            },
            None,
        );
        ctx.list.ResourceBarrier(&[GpuCtx::uav_barrier(Some(&tlas))]);
        ctx.list.SetComputeRootSignature(&root);
        ctx.list.SetPipelineState(&pso);
        ctx.list.SetDescriptorHeaps(&[Some(heap.clone())]);
        ctx.list
            .SetComputeRootDescriptorTable(0, heap.GetGPUDescriptorHandleForHeapStart());
        ctx.list.Dispatch(1, 1, 1);
        ctx.list.ResourceBarrier(&[GpuCtx::transition_barrier(
            &out_buf,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);
        ctx.list.CopyResource(&rb, &out_buf);
    }
    ctx.submit_and_wait()?;

    let bytes = ctx.read_readback(&rb, size_of::<RayTestResult>())?;
    let res: RayTestResult = unsafe { std::ptr::read_unaligned(bytes.as_ptr().cast()) };
    if res.hit0_status != 1
        || (res.hit0_t - 2.0).abs() > 1e-4
        || res.hit0_inst != 0
        || res.mask_miss_status != 0
        || res.mask_hit_status != 1
        || (res.mask_hit_t - 1.0).abs() > 1e-4
        || res.shadow_occluded != 1
        || res.shadow_clear != 0
        || (res.refl_dot - 1.0).abs() > 1e-4
    {
        bail!("Initial DXR RayQuery validation failed: {res:?}");
    }

    // Now test in-place TLAS update (move Instance 0 from z=2.0 -> z=3.5)
    let upd_inst = make_instances(3.5);
    ctx.write_upload(&inst_up, unsafe {
        std::slice::from_raw_parts(upd_inst.as_ptr().cast(), inst_bytes as usize)
    })?;
    tlas_inputs.Flags |= D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PERFORM_UPDATE;

    ctx.begin()?;
    unsafe {
        ctx.list.ResourceBarrier(&[GpuCtx::transition_barrier(
            &out_buf,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        )]);
        ctx.list.BuildRaytracingAccelerationStructure(
            &D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
                DestAccelerationStructureData: tlas.GetGPUVirtualAddress(),
                Inputs: tlas_inputs,
                SourceAccelerationStructureData: tlas.GetGPUVirtualAddress(),
                ScratchAccelerationStructureData: tlas_scratch.GetGPUVirtualAddress(),
            },
            None,
        );
        ctx.list.ResourceBarrier(&[GpuCtx::uav_barrier(Some(&tlas))]);
        ctx.list.SetComputeRootSignature(&root);
        ctx.list.SetPipelineState(&pso);
        ctx.list.SetDescriptorHeaps(&[Some(heap.clone())]);
        ctx.list
            .SetComputeRootDescriptorTable(0, heap.GetGPUDescriptorHandleForHeapStart());
        ctx.list.Dispatch(1, 1, 1);
        ctx.list.ResourceBarrier(&[GpuCtx::transition_barrier(
            &out_buf,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);
        ctx.list.CopyResource(&rb, &out_buf);
    }
    ctx.submit_and_wait()?;

    let bytes2 = ctx.read_readback(&rb, size_of::<RayTestResult>())?;
    let res2: RayTestResult = unsafe { std::ptr::read_unaligned(bytes2.as_ptr().cast()) };
    if res2.hit0_status != 1 || (res2.hit0_t - 3.5).abs() > 1e-4 {
        bail!("DXR TLAS PERFORM_UPDATE failed: expected t=3.5, got {res2:?}");
    }
    crate::outln!(
        "[PASS] dxr_rayquery_and_tlas_update (tier={}, t=2.0->3.5, mask_filter=OK, shadow=OK, refl_dot={:.4})",
        ctx.raytracing_tier, res2.refl_dot
    );
    Ok(())
}
