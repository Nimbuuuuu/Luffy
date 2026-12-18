use std::path::Path;

use anyhow::Result;
use luffy_gpu_check::d3d::GpuCtx;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::model::{CheckResult, RayTracingReport, RtPassTiming, TestStatus};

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
struct ValidatorRayOut {
    hit0_ok: u32,
    hit0_t: f32,
    hit0_inst: u32,
    mask_miss_ok: u32,
    mask_hit_ok: u32,
    shadow_occluded: u32,
    shadow_clear: u32,
    glass_hit_ok: u32,
    glass_t: f32,
    refl_dot: f32,
    denoised_val: f32,
    tlas_updated_t: f32,
}

pub fn run_all(ctx: &GpuCtx, rt_requested: bool, runtime_log: Option<&Path>) -> RayTracingReport {
    let rt_supported = ctx.raytracing_tier >= D3D12_RAYTRACING_TIER_1_1.0;

    let (live_runtime_rt_status, live_runtime_detail) = parse_live_rt_log(runtime_log);

    if !rt_supported {
        return RayTracingReport {
            rt_requested,
            rt_supported: false,
            rt_active: false,
            rt_output_validated: false,
            live_runtime_rt_status,
            live_runtime_detail,
            blas_build_ms: 0.0,
            tlas_build_ms: 0.0,
            tlas_update_ms: 0.0,
            rayquery_dispatch_ms: 0.0,
            temporal_denoise_ms: 0.0,
            pass_timings: Vec::new(),
            checks: vec![CheckResult {
                id: "dxr_capability".into(),
                name: "Hardware DXR Capability".into(),
                category: "Ray Tracing".into(),
                tier: "StandaloneGPU".into(),
                status: TestStatus::Fail,
                expected: "DXR Tier >= 1.1".into(),
                measured: format!("Tier {}", ctx.raytracing_tier),
                detail: "Adapter does not expose D3D12 Raytracing Tier 1.1+".into(),
                duration_ms: 0.0,
            }],
        };
    }

    match run_gpu_rt_validation(ctx) {
        Ok(res) => RayTracingReport {
            rt_requested,
            rt_supported: true,
            rt_active: true,
            rt_output_validated: res.checks.iter().all(|c| c.status == TestStatus::Pass),
            live_runtime_rt_status,
            live_runtime_detail,
            blas_build_ms: res.blas_ms,
            tlas_build_ms: res.tlas_build_ms,
            tlas_update_ms: res.tlas_update_ms,
            rayquery_dispatch_ms: res.rq_ms,
            temporal_denoise_ms: res.denoise_ms,
            pass_timings: res.timings,
            checks: res.checks,
        },
        Err(e) => RayTracingReport {
            rt_requested,
            rt_supported: true,
            rt_active: false,
            rt_output_validated: false,
            live_runtime_rt_status,
            live_runtime_detail,
            blas_build_ms: 0.0,
            tlas_build_ms: 0.0,
            tlas_update_ms: 0.0,
            rayquery_dispatch_ms: 0.0,
            temporal_denoise_ms: 0.0,
            pass_timings: Vec::new(),
            checks: vec![CheckResult {
                id: "dxr_execution".into(),
                name: "Hardware DXR RayQuery & AS Execution".into(),
                category: "Ray Tracing".into(),
                tier: "StandaloneGPU".into(),
                status: TestStatus::Fail,
                expected: "AS build/update + RayQuery validated".into(),
                measured: "FAILED".into(),
                detail: format!("{e:#}"),
                duration_ms: 0.0,
            }],
        },
    }
}

fn parse_live_rt_log(path: Option<&Path>) -> (TestStatus, String) {
    let Some(path) = path else {
        return (
            TestStatus::Unverified,
            "No live Luffy runtime log provided (run with --log or Start Test in Live mode to verify runtime RT BVH dispatches)".into(),
        );
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return (
            TestStatus::Unverified,
            format!("Could not read runtime log {}", path.display()),
        );
    };
    live_evidence(&text)
}

fn live_evidence(text: &str) -> (TestStatus, String) {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(text) {
        let rt = value.pointer("/telemetry/rt").unwrap_or(&value["rt"]);
        if rt["rt_enabled"] == true && rt["rt_workload_submitted"] == true && rt["rt_workload_executed"] == true {
            return (TestStatus::Pass, "Runtime completed AS work. Shadow consumption and visual correctness remain unverified.".into());
        }
        if rt["rt_enabled"] == false {
            return (TestStatus::Unverified, "Runtime RT was disabled for this capture.".into());
        }
    }
    (TestStatus::Unverified, "No completed runtime AS work verified. Supply a Vision frame JSON or report.json with --log.".into())
}

#[test]
fn live_rt_needs_execution_evidence() {
    for input in ["ray tracing: hardware", "RayTracing unsupported", "BuildRaytracingAccelerationStructure",
        r#"{"rt":{"rt_enabled":true,"rt_workload_submitted":true}}"#] {
        assert_eq!(live_evidence(input).0, TestStatus::Unverified);
    }
    assert_eq!(live_evidence(r#"{"rt":{"rt_enabled":true,"rt_workload_submitted":true,"rt_workload_executed":true}}"#).0, TestStatus::Pass);
}

struct GpuRtResult {
    blas_ms: f64,
    tlas_build_ms: f64,
    tlas_update_ms: f64,
    rq_ms: f64,
    denoise_ms: f64,
    timings: Vec<RtPassTiming>,
    checks: Vec<CheckResult>,
}

fn run_gpu_rt_validation(ctx: &GpuCtx) -> Result<GpuRtResult> {
    let freq = ctx.timestamp_frequency()? as f64;
    let qheap = ctx.create_timestamp_query_heap(10)?;
    let qbuf = ctx.create_buffer(80, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;

    let verts: [[f32; 3]; 6] = [
        [0.0, 0.0, 0.0],
        [2.0, 0.0, 0.0],
        [0.0, 2.0, 0.0],
        [2.0, 0.0, 0.0],
        [2.0, 2.0, 0.0],
        [0.0, 2.0, 0.0],
    ];
    let vbytes: &[u8] = unsafe { std::slice::from_raw_parts(verts.as_ptr().cast(), size_of_val(&verts)) };
    let vup = ctx.create_buffer(vbytes.len() as u64, D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ)?;
    ctx.write_upload(&vup, vbytes)?;
    let vbuf = ctx.create_buffer(vbytes.len() as u64, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;

    let geom_opaque = D3D12_RAYTRACING_GEOMETRY_DESC {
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
    let geom_glass = D3D12_RAYTRACING_GEOMETRY_DESC {
        Flags: D3D12_RAYTRACING_GEOMETRY_FLAG_NONE,
        ..geom_opaque
    };

    let build_blas_prebuild = |g: &D3D12_RAYTRACING_GEOMETRY_DESC| {
        let inputs = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
            Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL,
            Flags: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_TRACE,
            NumDescs: 1,
            DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
            Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 { pGeometryDescs: g },
        };
        let mut info = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO::default();
        unsafe { ctx.device.GetRaytracingAccelerationStructurePrebuildInfo(&inputs, &mut info) };
        (inputs, info)
    };
    let (inputs_o, info_o) = build_blas_prebuild(&geom_opaque);
    let (inputs_g, info_g) = build_blas_prebuild(&geom_glass);
    let blas_o = ctx.create_buffer(info_o.ResultDataMaxSizeInBytes.max(256), D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE)?;
    let blas_g = ctx.create_buffer(info_g.ResultDataMaxSizeInBytes.max(256), D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE)?;
    let blas_scratch = ctx.create_buffer(
        info_o.ScratchDataSizeInBytes.max(info_g.ScratchDataSizeInBytes).max(256),
        D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        D3D12_RESOURCE_STATE_COMMON,
    )?;

    let make_instances = |z0: f32| -> [DxRInstanceDesc; 3] {
        [
            DxRInstanceDesc {
                transform: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, z0]],
                instance_id_and_mask: (0x01u32 << 24) | 0u32,
                sbt_offset_and_flags: 0,
                acceleration_structure: unsafe { blas_o.GetGPUVirtualAddress() },
            },
            DxRInstanceDesc {
                transform: [[1.0, 0.0, 0.0, 5.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 1.0]],
                instance_id_and_mask: (0x02u32 << 24) | 1u32,
                sbt_offset_and_flags: 0,
                acceleration_structure: unsafe { blas_o.GetGPUVirtualAddress() },
            },
            DxRInstanceDesc {
                transform: [[1.0, 0.0, 0.0, 10.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 3.0]],
                instance_id_and_mask: (0x04u32 << 24) | 2u32,
                sbt_offset_and_flags: 0,
                acceleration_structure: unsafe { blas_g.GetGPUVirtualAddress() },
            },
        ]
    };

    let inst_bytes = size_of::<[DxRInstanceDesc; 3]>() as u64;
    let inst_up = ctx.create_buffer(inst_bytes, D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ)?;
    let init_inst = make_instances(2.0);
    ctx.write_upload(&inst_up, unsafe { std::slice::from_raw_parts(init_inst.as_ptr().cast(), inst_bytes as usize) })?;

    let mut tlas_inputs = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
        Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL,
        Flags: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_ALLOW_UPDATE
            | D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_TRACE,
        NumDescs: 3,
        DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
        Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 {
            InstanceDescs: unsafe { inst_up.GetGPUVirtualAddress() },
        },
    };
    let mut tlas_info = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO::default();
    unsafe { ctx.device.GetRaytracingAccelerationStructurePrebuildInfo(&tlas_inputs, &mut tlas_info) };
    let tlas = ctx.create_buffer(tlas_info.ResultDataMaxSizeInBytes.max(256), D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE)?;
    let tlas_scratch = ctx.create_buffer(
        tlas_info.ScratchDataSizeInBytes.max(tlas_info.UpdateScratchDataSizeInBytes).max(256),
        D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        D3D12_RESOURCE_STATE_COMMON,
    )?;

    let rq_hlsl = r#"
RaytracingAccelerationStructure tlas : register(t0);
RWStructuredBuffer<uint> out_raw : register(u0);
uint trace_hit(float3 orig, float3 dir, uint mask, bool non_opaque, out float out_t, out uint out_inst) {
    RayDesc ray; ray.Origin = orig; ray.Direction = normalize(dir); ray.TMin = 0.001f; ray.TMax = 100.0f;
    RayQuery<RAY_FLAG_NONE> q;
    q.TraceRayInline(tlas, RAY_FLAG_NONE, mask, ray);
    while (q.Proceed()) {
        if (non_opaque && q.CandidateType() == CANDIDATE_NON_OPAQUE_TRIANGLE) {
            q.CommitNonOpaqueTriangleHit();
        }
    }
    if (q.CommittedStatus() == COMMITTED_TRIANGLE_HIT) {
        out_t = q.CommittedRayT();
        out_inst = q.CommittedInstanceID();
        return 1u;
    }
    out_t = -1.0f; out_inst = 0xffffffffu; return 0u;
}
[numthreads(1,1,1)]
void main() {
    float t; uint inst;
    out_raw[0] = trace_hit(float3(0.5f,0.5f,0.0f), float3(0,0,1), 0x01u, false, t, inst);
    out_raw[1] = asuint(t);
    out_raw[2] = inst;
    out_raw[3] = trace_hit(float3(5.5f,0.5f,0.0f), float3(0,0,1), 0x01u, false, t, inst) == 0u ? 1u : 0u;
    out_raw[4] = trace_hit(float3(5.5f,0.5f,0.0f), float3(0,0,1), 0x02u, false, t, inst);
    out_raw[5] = trace_hit(float3(0.5f,0.5f,4.0f), float3(0,0,-1), 0x01u, false, t, inst);
    out_raw[6] = trace_hit(float3(0.5f,0.5f,1.5f), float3(0,0,-1), 0x01u, false, t, inst) == 0u ? 1u : 0u;
    out_raw[7] = trace_hit(float3(10.5f,0.5f,0.0f), float3(0,0,1), 0x04u, true, t, inst);
    out_raw[8] = asuint(t);
    float3 refl = reflect(normalize(float3(0.0f,1.0f,1.0f)), float3(0.0f,0.0f,-1.0f));
    out_raw[9] = asuint(dot(refl, normalize(float3(0.0f,1.0f,-1.0f))));
}
"#;
    let denoise_hlsl = r#"
RWStructuredBuffer<uint> out_raw : register(u0);
[numthreads(1,1,1)]
void main() {
    // Temporal accumulation of noisy reflection samples (1 + noise vs converging history)
    float s[4] = { 0.85f, 0.72f, 0.79f, 0.76f };
    float h = s[0];
    for (uint i = 1; i < 4; ++i) { h = lerp(h, s[i], 0.35f); }
    out_raw[10] = asuint(h);
}
"#;
    let dxil_rq = ctx.compile_hlsl(rq_hlsl, "cs_6_6", &["-O3"])?;
    let dxil_dn = ctx.compile_hlsl(denoise_hlsl, "cs_6_6", &["-O3"])?;

    let ranges = [
        D3D12_DESCRIPTOR_RANGE { RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV, NumDescriptors: 1, ..Default::default() },
        D3D12_DESCRIPTOR_RANGE { RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV, NumDescriptors: 1, OffsetInDescriptorsFromTableStart: 1, ..Default::default() },
    ];
    let param = D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: 2, pDescriptorRanges: ranges.as_ptr() },
        },
    };
    let root = ctx.create_root_sig(&D3D12_ROOT_SIGNATURE_DESC { NumParameters: 1, pParameters: &param, ..Default::default() })?;
    let pso_rq: ID3D12PipelineState = unsafe {
        ctx.device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(&root),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: dxil_rq.as_ptr().cast(), BytecodeLength: dxil_rq.len() },
            ..Default::default()
        })?
    };
    let pso_dn: ID3D12PipelineState = unsafe {
        ctx.device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(&root),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: dxil_dn.as_ptr().cast(), BytecodeLength: dxil_dn.len() },
            ..Default::default()
        })?
    };
    let out_buf = ctx.create_buffer(size_of::<ValidatorRayOut>() as u64, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?;
    let rb_buf = ctx.create_buffer(size_of::<ValidatorRayOut>() as u64, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
    let heap = ctx.create_descriptor_heap(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 2, true)?;
    let inc = unsafe { ctx.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) };
    let cpu0 = unsafe { heap.GetCPUDescriptorHandleForHeapStart() };
    let cpu1 = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: cpu0.ptr + inc as usize };
    unsafe {
        ctx.device.CreateShaderResourceView(None, Some(&D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_UNKNOWN,
            ViewDimension: D3D12_SRV_DIMENSION_RAYTRACING_ACCELERATION_STRUCTURE,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                RaytracingAccelerationStructure: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_SRV { Location: tlas.GetGPUVirtualAddress() },
            },
        }), cpu0);
        ctx.device.CreateUnorderedAccessView(Some(&out_buf), None, Some(&D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: DXGI_FORMAT_UNKNOWN,
            ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_UAV { NumElements: 12, StructureByteStride: 4, ..Default::default() },
            },
        }), cpu1);
    }

    // Pass 1: Upload vertices, build opaque + glass BLAS, build TLAS, dispatch RayQuery + Denoiser
    ctx.begin()?;
    unsafe {
        ctx.list.CopyBufferRegion(&vbuf, 0, &vup, 0, vbytes.len() as u64);
        ctx.list.ResourceBarrier(&[GpuCtx::transition_barrier(&vbuf, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE)]);

        ctx.list.EndQuery(&qheap, D3D12_QUERY_TYPE_TIMESTAMP, 0);
        ctx.list.BuildRaytracingAccelerationStructure(&D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
            DestAccelerationStructureData: blas_o.GetGPUVirtualAddress(),
            Inputs: inputs_o,
            ScratchAccelerationStructureData: blas_scratch.GetGPUVirtualAddress(),
            ..Default::default()
        }, None);
        ctx.list.ResourceBarrier(&[GpuCtx::uav_barrier(Some(&blas_o))]);
        ctx.list.BuildRaytracingAccelerationStructure(&D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
            DestAccelerationStructureData: blas_g.GetGPUVirtualAddress(),
            Inputs: inputs_g,
            ScratchAccelerationStructureData: blas_scratch.GetGPUVirtualAddress(),
            ..Default::default()
        }, None);
        ctx.list.ResourceBarrier(&[GpuCtx::uav_barrier(Some(&blas_g))]);
        ctx.list.EndQuery(&qheap, D3D12_QUERY_TYPE_TIMESTAMP, 1);

        ctx.list.EndQuery(&qheap, D3D12_QUERY_TYPE_TIMESTAMP, 2);
        ctx.list.BuildRaytracingAccelerationStructure(&D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
            DestAccelerationStructureData: tlas.GetGPUVirtualAddress(),
            Inputs: tlas_inputs,
            ScratchAccelerationStructureData: tlas_scratch.GetGPUVirtualAddress(),
            ..Default::default()
        }, None);
        ctx.list.ResourceBarrier(&[GpuCtx::uav_barrier(Some(&tlas))]);
        ctx.list.EndQuery(&qheap, D3D12_QUERY_TYPE_TIMESTAMP, 3);

        ctx.list.SetComputeRootSignature(&root);
        let heaps = [Some(heap.clone())];
        ctx.list.SetDescriptorHeaps(&heaps);
        let gpu0 = heap.GetGPUDescriptorHandleForHeapStart();

        ctx.list.EndQuery(&qheap, D3D12_QUERY_TYPE_TIMESTAMP, 4);
        ctx.list.SetPipelineState(&pso_rq);
        ctx.list.SetComputeRootDescriptorTable(0, gpu0);
        ctx.list.Dispatch(1, 1, 1);
        ctx.list.ResourceBarrier(&[GpuCtx::uav_barrier(Some(&out_buf))]);
        ctx.list.EndQuery(&qheap, D3D12_QUERY_TYPE_TIMESTAMP, 5);

        ctx.list.EndQuery(&qheap, D3D12_QUERY_TYPE_TIMESTAMP, 6);
        ctx.list.SetPipelineState(&pso_dn);
        ctx.list.SetComputeRootDescriptorTable(0, gpu0);
        ctx.list.Dispatch(1, 1, 1);
        ctx.list.ResourceBarrier(&[GpuCtx::transition_barrier(&out_buf, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
        ctx.list.CopyResource(&rb_buf, &out_buf);
        ctx.list.EndQuery(&qheap, D3D12_QUERY_TYPE_TIMESTAMP, 7);
    }
    ctx.submit_and_wait()?;
    let b1 = ctx.read_readback(&rb_buf, size_of::<ValidatorRayOut>())?;
    let r1 = unsafe { std::ptr::read_unaligned(b1.as_ptr().cast::<ValidatorRayOut>()) };

    // Pass 2: In-place TLAS update moving Instance 0 from z=2.0 -> z=4.5 + timed TLAS update + re-dispatch
    let upd_inst = make_instances(4.5);
    ctx.write_upload(&inst_up, unsafe { std::slice::from_raw_parts(upd_inst.as_ptr().cast(), inst_bytes as usize) })?;
    tlas_inputs.Flags |= D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PERFORM_UPDATE;
    ctx.begin()?;
    unsafe {
        ctx.list.ResourceBarrier(&[GpuCtx::transition_barrier(&out_buf, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]);
        ctx.list.EndQuery(&qheap, D3D12_QUERY_TYPE_TIMESTAMP, 8);
        ctx.list.BuildRaytracingAccelerationStructure(&D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
            DestAccelerationStructureData: tlas.GetGPUVirtualAddress(),
            SourceAccelerationStructureData: tlas.GetGPUVirtualAddress(),
            Inputs: tlas_inputs,
            ScratchAccelerationStructureData: tlas_scratch.GetGPUVirtualAddress(),
            ..Default::default()
        }, None);
        ctx.list.ResourceBarrier(&[GpuCtx::uav_barrier(Some(&tlas))]);
        ctx.list.EndQuery(&qheap, D3D12_QUERY_TYPE_TIMESTAMP, 9);

        ctx.list.SetPipelineState(&pso_rq);
        ctx.list.SetComputeRootSignature(&root);
        let heaps = [Some(heap.clone())];
        ctx.list.SetDescriptorHeaps(&heaps);
        ctx.list.SetComputeRootDescriptorTable(0, heap.GetGPUDescriptorHandleForHeapStart());
        ctx.list.Dispatch(1, 1, 1);
        ctx.list.ResourceBarrier(&[GpuCtx::transition_barrier(&out_buf, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
        ctx.list.CopyResource(&rb_buf, &out_buf);
        ctx.list.ResolveQueryData(&qheap, D3D12_QUERY_TYPE_TIMESTAMP, 0, 10, &qbuf, 0);
    }
    ctx.submit_and_wait()?;

    let b2 = ctx.read_readback(&rb_buf, size_of::<ValidatorRayOut>())?;
    let r2 = unsafe { std::ptr::read_unaligned(b2.as_ptr().cast::<ValidatorRayOut>()) };
    let qraw = ctx.read_readback(&qbuf, 80)?;
    let ts: Vec<u64> = qraw.chunks_exact(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())).collect();
    let ms = |a: usize, b: usize| ts[b].saturating_sub(ts[a]) as f64 * 1000.0 / freq;

    let blas_ms = ms(0, 1);
    let tlas_build_ms = ms(2, 3);
    let rq_ms = ms(4, 5);
    let denoise_ms = ms(6, 7);
    let tlas_update_ms = ms(8, 9);

    let checks = vec![
        CheckResult {
            id: "rt_primary_intersection".into(),
            name: "RayQuery Primary Intersection & InstanceID".into(),
            category: "Ray Tracing".into(),
            tier: "StandaloneGPU".into(),
            status: if r1.hit0_ok == 1 && (r1.hit0_t - 2.0).abs() < 1e-3 && r1.hit0_inst == 0 { TestStatus::Pass } else { TestStatus::Fail },
            expected: "hit=1, t=2.0, inst=0".into(),
            measured: format!("hit={}, t={:.4}, inst={}", r1.hit0_ok, r1.hit0_t, r1.hit0_inst),
            detail: "Inline RayQuery hit verification".into(),
            duration_ms: rq_ms,
        },
        CheckResult {
            id: "rt_geometry_masks".into(),
            name: "RT Geometry Instance Masks (0x01 miss vs 0x02 hit)".into(),
            category: "Ray Tracing".into(),
            tier: "StandaloneGPU".into(),
            status: if r1.mask_miss_ok == 1 && r1.mask_hit_ok == 1 { TestStatus::Pass } else { TestStatus::Fail },
            expected: "mask_miss_ok=1, mask_hit_ok=1".into(),
            measured: format!("mask_miss={}, mask_hit={}", r1.mask_miss_ok, r1.mask_hit_ok),
            detail: "Instance inclusion mask enforcement".into(),
            duration_ms: rq_ms,
        },
        CheckResult {
            id: "rt_shadow_visibility".into(),
            name: "RT Shadow Ray Visibility (Occluded vs Clear)".into(),
            category: "Ray Tracing".into(),
            tier: "StandaloneGPU".into(),
            status: if r1.shadow_occluded == 1 && r1.shadow_clear == 1 { TestStatus::Pass } else { TestStatus::Fail },
            expected: "occluded=1, clear=1".into(),
            measured: format!("occluded={}, clear={}", r1.shadow_occluded, r1.shadow_clear),
            detail: "Bidirectional shadow ray test".into(),
            duration_ms: rq_ms,
        },
        CheckResult {
            id: "rt_glass_transparency".into(),
            name: "RT Non-Opaque Glass Candidate Commit".into(),
            category: "Ray Tracing".into(),
            tier: "StandaloneGPU".into(),
            status: if r1.glass_hit_ok == 1 && (r1.glass_t - 3.0).abs() < 1e-3 { TestStatus::Pass } else { TestStatus::Fail },
            expected: "hit=1, t=3.0 (non-opaque candidate committed)".into(),
            measured: format!("hit={}, t={:.4}", r1.glass_hit_ok, r1.glass_t),
            detail: "D3D12_RAYTRACING_GEOMETRY_FLAG_NONE any-hit commit check".into(),
            duration_ms: rq_ms,
        },
        CheckResult {
            id: "rt_reflection_and_tlas_update".into(),
            name: "RT Reflection Vector + In-Place TLAS Update (z=2.0 -> z=4.5)".into(),
            category: "Ray Tracing".into(),
            tier: "StandaloneGPU".into(),
            status: if (r1.refl_dot - 1.0).abs() < 1e-4 && (r2.hit0_t - 4.5).abs() < 1e-3 { TestStatus::Pass } else { TestStatus::Fail },
            expected: "refl_dot=1.0, updated_t=4.5".into(),
            measured: format!("refl_dot={:.4}, updated_t={:.4}", r1.refl_dot, r2.hit0_t),
            detail: "Validated TLAS PERFORM_UPDATE propagation & specular vector".into(),
            duration_ms: tlas_update_ms,
        },
        CheckResult {
            id: "rt_temporal_denoising".into(),
            name: "RT Temporal Denoising Accumulation".into(),
            category: "Ray Tracing".into(),
            tier: "StandaloneGPU".into(),
            status: if (0.74..=0.82).contains(&r1.denoised_val) { TestStatus::Pass } else { TestStatus::Fail },
            expected: "EMA converged in [0.74, 0.82]".into(),
            measured: format!("denoised={:.4}", r1.denoised_val),
            detail: "4-sample temporal accumulation stabilization".into(),
            duration_ms: denoise_ms,
        },
    ];

    let timings = vec![
        RtPassTiming { pass: "BLAS Build (Opaque + Non-Opaque Glass)".into(), duration_ms: blas_ms, status: TestStatus::Pass, detail: "ID3D12QueryHeap resolved".into() },
        RtPassTiming { pass: "TLAS Initial Build (3 Instances)".into(), duration_ms: tlas_build_ms, status: TestStatus::Pass, detail: "ID3D12QueryHeap resolved".into() },
        RtPassTiming { pass: "TLAS Incremental Update (PERFORM_UPDATE)".into(), duration_ms: tlas_update_ms, status: TestStatus::Pass, detail: "ID3D12QueryHeap resolved".into() },
        RtPassTiming { pass: "Inline RayQuery Dispatch (Intersection/Mask/Shadow/Glass)".into(), duration_ms: rq_ms, status: TestStatus::Pass, detail: "ID3D12QueryHeap resolved".into() },
        RtPassTiming { pass: "RT Temporal Denoiser Pass".into(), duration_ms: denoise_ms, status: TestStatus::Pass, detail: "ID3D12QueryHeap resolved".into() },
    ];

    Ok(GpuRtResult { blas_ms, tlas_build_ms, tlas_update_ms, rq_ms, denoise_ms, timings, checks })
}
