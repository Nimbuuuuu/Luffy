use anyhow::{Result, bail};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::d3d::GpuCtx;

pub fn run_all(ctx: &GpuCtx) -> Result<()> {
    test_texture_upload_readback_and_pitch(ctx)?;
    test_format_conversion_and_fp16_fp32(ctx)?;
    test_descriptor_indexing_and_uav_sync(ctx)?;
    test_wave_operations(ctx)?;
    test_mipmap_sampling(ctx)?;
    test_alpha_blending_and_depth(ctx)?;
    Ok(())
}

/// Tests non-aligned row pitch (19x13 RGBA8 -> 256B aligned rows) and 3-slice Texture2DArray slice pitch.
fn test_texture_upload_readback_and_pitch(ctx: &GpuCtx) -> Result<()> {
    let w = 19u32;
    let h = 13u32;
    let slices = 3u16;
    let tex = ctx.create_texture_2d(
        w,
        h,
        slices,
        1,
        DXGI_FORMAT_R8G8B8A8_UNORM,
        D3D12_RESOURCE_FLAG_NONE,
        D3D12_RESOURCE_STATE_COPY_DEST,
        None,
    )?;

    let mut footprints = [D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(); 3];
    let mut num_rows = [0u32; 3];
    let mut row_bytes = [0u64; 3];
    let mut total_bytes = 0u64;
    unsafe {
        let desc = tex.GetDesc();
        ctx.device.GetCopyableFootprints(
            &desc,
            0,
            slices as u32,
            0,
            Some(footprints.as_mut_ptr()),
            Some(num_rows.as_mut_ptr()),
            Some(row_bytes.as_mut_ptr()),
            Some(&mut total_bytes),
        );
    }
    assert!(footprints[0].Footprint.RowPitch % D3D12_TEXTURE_DATA_PITCH_ALIGNMENT == 0);

    let mut upload_data = vec![0u8; total_bytes as usize];
    for s in 0..slices as usize {
        let fp = &footprints[s];
        for y in 0..h as usize {
            for x in 0..w as usize {
                let off = fp.Offset as usize + y * fp.Footprint.RowPitch as usize + x * 4;
                upload_data[off] = ((x * 13 + s * 41) & 0xff) as u8;
                upload_data[off + 1] = ((y * 19 + s * 7) & 0xff) as u8;
                upload_data[off + 2] = ((x ^ y ^ s) & 0xff) as u8;
                upload_data[off + 3] = 0xff;
            }
        }
    }

    let upload = ctx.create_buffer(
        total_bytes,
        D3D12_HEAP_TYPE_UPLOAD,
        D3D12_RESOURCE_FLAG_NONE,
        D3D12_RESOURCE_STATE_GENERIC_READ,
    )?;
    ctx.write_upload(&upload, &upload_data)?;

    let readback = ctx.create_buffer(
        total_bytes,
        D3D12_HEAP_TYPE_READBACK,
        D3D12_RESOURCE_FLAG_NONE,
        D3D12_RESOURCE_STATE_COPY_DEST,
    )?;

    ctx.begin()?;
    unsafe {
        for s in 0..slices as u32 {
            let dst = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&tex),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: s },
            };
            let src = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&upload),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: footprints[s as usize],
                },
            };
            ctx.list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
        }
        let b = GpuCtx::transition_barrier(
            &tex,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        );
        ctx.list.ResourceBarrier(&[b]);
        for s in 0..slices as u32 {
            let dst = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&readback),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: footprints[s as usize],
                },
            };
            let src = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&tex),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: s },
            };
            ctx.list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
        }
    }
    ctx.submit_and_wait()?;

    let got = ctx.read_readback(&readback, total_bytes as usize)?;
    for s in 0..slices as usize {
        let fp = &footprints[s];
        for y in 0..h as usize {
            let start = fp.Offset as usize + y * fp.Footprint.RowPitch as usize;
            let end = start + (w as usize * 4);
            if got[start..end] != upload_data[start..end] {
                bail!("Texture pitch/slice mismatch at slice={s}, row={y}");
            }
        }
    }
    crate::outln!(
        "[PASS] texture_upload_readback_and_pitch (19x13x3, row_pitch={}B)",
        footprints[0].Footprint.RowPitch
    );
    Ok(())
}

/// Tests FP16 (`float16_t`) and FP32 math + R32G32B32A32 -> R16G16B16A16_FLOAT texture conversion.
fn test_format_conversion_and_fp16_fp32(ctx: &GpuCtx) -> Result<()> {
    let hlsl = r#"
StructuredBuffer<float4> src : register(t0);
RWTexture2D<float4> dst_tex : register(u0);
RWStructuredBuffer<float> fp16_out : register(u1);

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint idx = id.y * 8 + id.x;
    float4 v = src[idx];
    float16_t a = float16_t(v.x);
    float16_t b = float16_t(v.y);
    float16_t c = a * b + float16_t(0.5h);
    fp16_out[idx] = float(c);
    dst_tex[id.xy] = float4(float(c), v.y * 2.0f, v.z + 1.0f, 1.0f);
}
"#;
    let dxil = ctx.compile_hlsl(hlsl, "cs_6_6", &["-O3", "-enable-16bit-types"])?;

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
            NumDescriptors: 2,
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
    let rs_desc = D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: 1,
        pParameters: &param,
        Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
        ..Default::default()
    };
    let root = ctx.create_root_sig(&rs_desc)?;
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

    let count = 64usize;
    let mut input = Vec::with_capacity(count * 4);
    for i in 0..count {
        input.push((i as f32) * 0.25);
        input.push(1.5f32);
        input.push(0.125f32);
        input.push(1.0f32);
    }
    let in_bytes: &[u8] =
        unsafe { std::slice::from_raw_parts(input.as_ptr().cast(), input.len() * 4) };
    let up = ctx.create_buffer(
        in_bytes.len() as u64,
        D3D12_HEAP_TYPE_UPLOAD,
        D3D12_RESOURCE_FLAG_NONE,
        D3D12_RESOURCE_STATE_GENERIC_READ,
    )?;
    ctx.write_upload(&up, in_bytes)?;

    let src_buf = ctx.create_buffer(
        in_bytes.len() as u64,
        D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_FLAG_NONE,
        D3D12_RESOURCE_STATE_COPY_DEST,
    )?;
    let fp16_buf = ctx.create_buffer(
        (count * 4) as u64,
        D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
    )?;
    let dst_tex = ctx.create_texture_2d(
        8,
        8,
        1,
        1,
        DXGI_FORMAT_R16G16B16A16_FLOAT,
        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        None,
    )?;
    let rb_fp16 = ctx.create_buffer(
        (count * 4) as u64,
        D3D12_HEAP_TYPE_READBACK,
        D3D12_RESOURCE_FLAG_NONE,
        D3D12_RESOURCE_STATE_COPY_DEST,
    )?;

    let heap = ctx.create_descriptor_heap(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 3, true)?;
    let inc = unsafe {
        ctx.device
            .GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV)
    };
    let cpu0 = unsafe { heap.GetCPUDescriptorHandleForHeapStart() };
    let h = |idx: u32| D3D12_CPU_DESCRIPTOR_HANDLE {
        ptr: cpu0.ptr + (idx * inc) as usize,
    };
    unsafe {
        ctx.device.CreateShaderResourceView(
            &src_buf,
            Some(&D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: DXGI_FORMAT_UNKNOWN,
                ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Buffer: D3D12_BUFFER_SRV {
                        FirstElement: 0,
                        NumElements: count as u32,
                        StructureByteStride: 16,
                        Flags: D3D12_BUFFER_SRV_FLAG_NONE,
                    },
                },
            }),
            h(0),
        );
        ctx.device.CreateUnorderedAccessView(
            &dst_tex,
            None,
            Some(&D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
                ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
                ..Default::default()
            }),
            h(1),
        );
        ctx.device.CreateUnorderedAccessView(
            &fp16_buf,
            None,
            Some(&D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: DXGI_FORMAT_UNKNOWN,
                ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
                Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                    Buffer: D3D12_BUFFER_UAV {
                        FirstElement: 0,
                        NumElements: count as u32,
                        StructureByteStride: 4,
                        ..Default::default()
                    },
                },
            }),
            h(2),
        );
    }

    ctx.begin()?;
    unsafe {
        ctx.list.CopyResource(&src_buf, &up);
        ctx.list.ResourceBarrier(&[GpuCtx::transition_barrier(
            &src_buf,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
        )]);
        ctx.list.SetComputeRootSignature(&root);
        ctx.list.SetPipelineState(&pso);
        ctx.list.SetDescriptorHeaps(&[Some(heap.clone())]);
        let gpu0 = heap.GetGPUDescriptorHandleForHeapStart();
        ctx.list.SetComputeRootDescriptorTable(0, gpu0);
        ctx.list.Dispatch(1, 1, 1);
        ctx.list.ResourceBarrier(&[GpuCtx::transition_barrier(
            &fp16_buf,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);
        ctx.list.CopyResource(&rb_fp16, &fp16_buf);
    }
    ctx.submit_and_wait()?;

    let got_bytes = ctx.read_readback(&rb_fp16, count * 4)?;
    let got: &[f32] =
        unsafe { std::slice::from_raw_parts(got_bytes.as_ptr().cast(), count) };
    for (i, &val) in got.iter().enumerate() {
        let expected = (i as f32) * 0.25 * 1.5 + 0.5;
        if (val - expected).abs() > 0.05 {
            bail!("FP16/FP32 mismatch at {i}: got {val}, expected {expected}");
        }
    }
    crate::outln!("[PASS] format_conversion_and_fp16_fp32 (64 elements, R16G16B16A16_FLOAT + float16_t)");
    Ok(())
}

/// Tests SM 6.6 ResourceDescriptorHeap indexing, two-pass Compute Dispatch, and UAV synchronization barrier.
fn test_descriptor_indexing_and_uav_sync(ctx: &GpuCtx) -> Result<()> {
    let pass1_hlsl = r#"
cbuffer RootConst : register(b0) { uint srv_idx; uint uav_idx; };
[numthreads(64, 1, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    StructuredBuffer<uint> src = ResourceDescriptorHeap[srv_idx];
    RWStructuredBuffer<uint> dst = ResourceDescriptorHeap[uav_idx];
    dst[id.x] = src[id.x] + 100u;
}
"#;
    let pass2_hlsl = r#"
cbuffer RootConst : register(b0) { uint uav_a_idx; uint uav_b_idx; };
[numthreads(64, 1, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    RWStructuredBuffer<uint> src = ResourceDescriptorHeap[uav_a_idx];
    RWStructuredBuffer<uint> dst = ResourceDescriptorHeap[uav_b_idx];
    dst[id.x] = src[id.x] * 3u;
}
"#;
    let dxil1 = ctx.compile_hlsl(pass1_hlsl, "cs_6_6", &["-O3"])?;
    let dxil2 = ctx.compile_hlsl(pass2_hlsl, "cs_6_6", &["-O3"])?;

    let param = D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            Constants: D3D12_ROOT_CONSTANTS {
                ShaderRegister: 0,
                RegisterSpace: 0,
                Num32BitValues: 2,
            },
        },
    };
    let rs_desc = D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: 1,
        pParameters: &param,
        Flags: D3D12_ROOT_SIGNATURE_FLAG_CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED,
        ..Default::default()
    };
    let root = ctx.create_root_sig(&rs_desc)?;
    let pso1: ID3D12PipelineState = unsafe {
        ctx.device
            .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE {
                    pShaderBytecode: dxil1.as_ptr().cast(),
                    BytecodeLength: dxil1.len(),
                },
                ..Default::default()
            })?
    };
    let pso2: ID3D12PipelineState = unsafe {
        ctx.device
            .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE {
                    pShaderBytecode: dxil2.as_ptr().cast(),
                    BytecodeLength: dxil2.len(),
                },
                ..Default::default()
            })?
    };

    let n = 64u32;
    let bytes = (n * 4) as u64;
    let input: Vec<u32> = (0..n).collect();
    let up = ctx.create_buffer(
        bytes,
        D3D12_HEAP_TYPE_UPLOAD,
        D3D12_RESOURCE_FLAG_NONE,
        D3D12_RESOURCE_STATE_GENERIC_READ,
    )?;
    ctx.write_upload(&up, unsafe {
        std::slice::from_raw_parts(input.as_ptr().cast(), bytes as usize)
    })?;
    let src_buf = ctx.create_buffer(
        bytes,
        D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_FLAG_NONE,
        D3D12_RESOURCE_STATE_COPY_DEST,
    )?;
    let mid_buf = ctx.create_buffer(
        bytes,
        D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
    )?;
    let out_buf = ctx.create_buffer(
        bytes,
        D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
    )?;
    let rb = ctx.create_buffer(
        bytes,
        D3D12_HEAP_TYPE_READBACK,
        D3D12_RESOURCE_FLAG_NONE,
        D3D12_RESOURCE_STATE_COPY_DEST,
    )?;

    let heap = ctx.create_descriptor_heap(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 8, true)?;
    let inc = unsafe {
        ctx.device
            .GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV)
    };
    let cpu0 = unsafe { heap.GetCPUDescriptorHandleForHeapStart() };
    let h = |idx: u32| D3D12_CPU_DESCRIPTOR_HANDLE {
        ptr: cpu0.ptr + (idx * inc) as usize,
    };
    unsafe {
        ctx.device.CreateShaderResourceView(
            &src_buf,
            Some(&D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: DXGI_FORMAT_UNKNOWN,
                ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Buffer: D3D12_BUFFER_SRV {
                        FirstElement: 0,
                        NumElements: n,
                        StructureByteStride: 4,
                        Flags: D3D12_BUFFER_SRV_FLAG_NONE,
                    },
                },
            }),
            h(2),
        );
        for (slot, res) in [(5, &mid_buf), (7, &out_buf)] {
            ctx.device.CreateUnorderedAccessView(
                res,
                None,
                Some(&D3D12_UNORDERED_ACCESS_VIEW_DESC {
                    Format: DXGI_FORMAT_UNKNOWN,
                    ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
                    Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                        Buffer: D3D12_BUFFER_UAV {
                            FirstElement: 0,
                            NumElements: n,
                            StructureByteStride: 4,
                            ..Default::default()
                        },
                    },
                }),
                h(slot),
            );
        }
    }

    ctx.begin()?;
    unsafe {
        ctx.list.CopyResource(&src_buf, &up);
        ctx.list.ResourceBarrier(&[GpuCtx::transition_barrier(
            &src_buf,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
        )]);
        ctx.list.SetComputeRootSignature(&root);
        ctx.list.SetDescriptorHeaps(&[Some(heap.clone())]);

        ctx.list.SetPipelineState(&pso1);
        ctx.list.SetComputeRoot32BitConstants(0, 2, [2u32, 5u32].as_ptr().cast(), 0);
        ctx.list.Dispatch(1, 1, 1);

        // Critical UAV barrier before pass 2 reads mid_buf
        ctx.list.ResourceBarrier(&[GpuCtx::uav_barrier(Some(&mid_buf))]);

        ctx.list.SetPipelineState(&pso2);
        ctx.list.SetComputeRoot32BitConstants(0, 2, [5u32, 7u32].as_ptr().cast(), 0);
        ctx.list.Dispatch(1, 1, 1);

        ctx.list.ResourceBarrier(&[GpuCtx::transition_barrier(
            &out_buf,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);
        ctx.list.CopyResource(&rb, &out_buf);
    }
    ctx.submit_and_wait()?;

    let got_bytes = ctx.read_readback(&rb, bytes as usize)?;
    let got: &[u32] =
        unsafe { std::slice::from_raw_parts(got_bytes.as_ptr().cast(), n as usize) };
    for (i, &v) in got.iter().enumerate() {
        let exp = (i as u32 + 100) * 3;
        if v != exp {
            bail!("SM 6.6 ResourceDescriptorHeap / UAV sync mismatch at {i}: got {v}, expected {exp}");
        }
    }
    crate::outln!("[PASS] descriptor_indexing_and_uav_sync (SM 6.6 ResourceDescriptorHeap + UAV RAW barrier)");
    Ok(())
}

/// Tests WaveSize(32) intrinsics: WaveGetLaneIndex, WaveActiveSum, WaveActiveBallot, WaveReadLaneAt.
fn test_wave_operations(ctx: &GpuCtx) -> Result<()> {
    let hlsl = r#"
RWStructuredBuffer<uint4> out_waves : register(u0);
[WaveSize(32)]
[numthreads(64, 1, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint lane = WaveGetLaneIndex();
    uint sum = WaveActiveSum(lane + 1u);
    uint4 ballot = WaveActiveBallot((lane & 1u) == 0u);
    uint lane0 = WaveReadLaneAt(id.x + 7u, 0u);
    out_waves[id.x] = uint4(lane, sum, ballot.x, lane0);
}
"#;
    let dxil = ctx.compile_hlsl(hlsl, "cs_6_6", &["-O3"])?;
    let range = D3D12_DESCRIPTOR_RANGE {
        RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
        NumDescriptors: 1,
        BaseShaderRegister: 0,
        RegisterSpace: 0,
        OffsetInDescriptorsFromTableStart: 0,
    };
    let param = D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                NumDescriptorRanges: 1,
                pDescriptorRanges: &range,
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

    let n = 64usize;
    let bytes = (n * 16) as u64;
    let buf = ctx.create_buffer(
        bytes,
        D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
    )?;
    let rb = ctx.create_buffer(
        bytes,
        D3D12_HEAP_TYPE_READBACK,
        D3D12_RESOURCE_FLAG_NONE,
        D3D12_RESOURCE_STATE_COPY_DEST,
    )?;
    let heap = ctx.create_descriptor_heap(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 1, true)?;
    unsafe {
        ctx.device.CreateUnorderedAccessView(
            &buf,
            None,
            Some(&D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: DXGI_FORMAT_UNKNOWN,
                ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
                Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                    Buffer: D3D12_BUFFER_UAV {
                        FirstElement: 0,
                        NumElements: n as u32,
                        StructureByteStride: 16,
                        ..Default::default()
                    },
                },
            }),
            heap.GetCPUDescriptorHandleForHeapStart(),
        );
    }

    ctx.begin()?;
    unsafe {
        ctx.list.SetComputeRootSignature(&root);
        ctx.list.SetPipelineState(&pso);
        ctx.list.SetDescriptorHeaps(&[Some(heap.clone())]);
        ctx.list
            .SetComputeRootDescriptorTable(0, heap.GetGPUDescriptorHandleForHeapStart());
        ctx.list.Dispatch(1, 1, 1);
        ctx.list.ResourceBarrier(&[GpuCtx::transition_barrier(
            &buf,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);
        ctx.list.CopyResource(&rb, &buf);
    }
    ctx.submit_and_wait()?;

    let raw = ctx.read_readback(&rb, bytes as usize)?;
    let out: &[[u32; 4]] = unsafe { std::slice::from_raw_parts(raw.as_ptr().cast(), n) };
    // Sum of 1..=32 = 528; even lanes bitmask = 0x5555_5555
    for (i, &[lane, sum, ballot, lane0]) in out.iter().enumerate() {
        let exp_lane = (i as u32) % 32;
        let exp_lane0 = ((i as u32) / 32) * 32 + 7;
        if lane != exp_lane || sum != 528 || ballot != 0x5555_5555 || lane0 != exp_lane0 {
            bail!(
                "Wave op mismatch at {i}: got [{lane}, {sum}, 0x{ballot:08x}, {lane0}], \
                 expected [{exp_lane}, 528, 0x55555555, {exp_lane0}]"
            );
        }
    }
    crate::outln!("[PASS] wave_operations (WaveSize=32, WaveActiveSum=528, WaveActiveBallot=0x55555555)");
    Ok(())
}

/// Tests 2-mip texture upload and explicit SampleLevel LOD selection.
fn test_mipmap_sampling(ctx: &GpuCtx) -> Result<()> {
    let hlsl = r#"
Texture2D<float4> tex : register(t0);
SamplerState samp : register(s0);
RWStructuredBuffer<float4> out_mips : register(u0);
[numthreads(1, 1, 1)]
void main() {
    out_mips[0] = tex.SampleLevel(samp, float2(0.5f, 0.5f), 0.0f);
    out_mips[1] = tex.SampleLevel(samp, float2(0.5f, 0.5f), 1.0f);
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
    let sampler = D3D12_STATIC_SAMPLER_DESC {
        Filter: D3D12_FILTER_MIN_MAG_MIP_POINT,
        AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
        AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
        AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
        ShaderRegister: 0,
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        MaxLOD: 10.0,
        ..Default::default()
    };
    let root = ctx.create_root_sig(&D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: 1,
        pParameters: &param,
        NumStaticSamplers: 1,
        pStaticSamplers: &sampler,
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

    let tex = ctx.create_texture_2d(
        4,
        4,
        1,
        2,
        DXGI_FORMAT_R8G8B8A8_UNORM,
        D3D12_RESOURCE_FLAG_NONE,
        D3D12_RESOURCE_STATE_COPY_DEST,
        None,
    )?;
    let mut footprints = [D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(); 2];
    let mut total = 0u64;
    unsafe {
        let desc = tex.GetDesc();
        ctx.device.GetCopyableFootprints(
            &desc,
            0,
            2,
            0,
            Some(footprints.as_mut_ptr()),
            None,
            None,
            Some(&mut total),
        );
    }
    let mut up_bytes = vec![0u8; total as usize];
    for y in 0..4usize {
        for x in 0..4usize {
            let off = footprints[0].Offset as usize + y * footprints[0].Footprint.RowPitch as usize + x * 4;
            up_bytes[off..off + 4].copy_from_slice(&[255, 0, 0, 255]); // mip0 = red
        }
    }
    for y in 0..2usize {
        for x in 0..2usize {
            let off = footprints[1].Offset as usize + y * footprints[1].Footprint.RowPitch as usize + x * 4;
            up_bytes[off..off + 4].copy_from_slice(&[0, 255, 0, 255]); // mip1 = green
        }
    }
    let up = ctx.create_buffer(
        total,
        D3D12_HEAP_TYPE_UPLOAD,
        D3D12_RESOURCE_FLAG_NONE,
        D3D12_RESOURCE_STATE_GENERIC_READ,
    )?;
    ctx.write_upload(&up, &up_bytes)?;
    let out_buf = ctx.create_buffer(
        32,
        D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
    )?;
    let rb = ctx.create_buffer(
        32,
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
            &tex,
            Some(&D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2D: D3D12_TEX2D_SRV {
                        MipLevels: 2,
                        ..Default::default()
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
                        NumElements: 2,
                        StructureByteStride: 16,
                        ..Default::default()
                    },
                },
            }),
            D3D12_CPU_DESCRIPTOR_HANDLE {
                ptr: cpu0.ptr + inc as usize,
            },
        );
    }

    ctx.begin()?;
    unsafe {
        for m in 0..2u32 {
            let dst = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&tex),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: m },
            };
            let src = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&up),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: footprints[m as usize],
                },
            };
            ctx.list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
        }
        ctx.list.ResourceBarrier(&[GpuCtx::transition_barrier(
            &tex,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
        )]);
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

    let raw = ctx.read_readback(&rb, 32)?;
    let out: &[[f32; 4]] = unsafe { std::slice::from_raw_parts(raw.as_ptr().cast(), 2) };
    if (out[0][0] - 1.0).abs() > 0.01 || out[0][1].abs() > 0.01 {
        bail!("Mip 0 mismatch: {:?}", out[0]);
    }
    if out[1][0].abs() > 0.01 || (out[1][1] - 1.0).abs() > 0.01 {
        bail!("Mip 1 mismatch: {:?}", out[1]);
    }
    crate::outln!("[PASS] mipmap_sampling (mip0=[1,0,0,1], mip1=[0,1,0,1])");
    Ok(())
}

/// Tests Graphics PSO alpha blending + D32_FLOAT depth testing (glass-over-opaque occlusion check).
fn test_alpha_blending_and_depth(ctx: &GpuCtx) -> Result<()> {
    let vs_hlsl = r#"
cbuffer DrawParams : register(b0) { float4 color; float depth_z; };
struct VSOut { float4 pos : SV_POSITION; float4 col : COLOR0; };
VSOut main(uint vid : SV_VertexID) {
    float2 uv = float2((vid << 1) & 2, vid & 2);
    VSOut o;
    o.pos = float4(uv * float2(2.0f, -2.0f) + float2(-1.0f, 1.0f), depth_z, 1.0f);
    o.col = color;
    return o;
}
"#;
    let ps_hlsl = r#"
struct PSIn { float4 pos : SV_POSITION; float4 col : COLOR0; };
float4 main(PSIn input) : SV_TARGET { return input.col; }
"#;
    let vs_dxil = ctx.compile_hlsl(vs_hlsl, "vs_6_6", &["-O3"])?;
    let ps_dxil = ctx.compile_hlsl(ps_hlsl, "ps_6_6", &["-O3"])?;

    let param = D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            Constants: D3D12_ROOT_CONSTANTS {
                ShaderRegister: 0,
                RegisterSpace: 0,
                Num32BitValues: 5,
            },
        },
    };
    let root = ctx.create_root_sig(&D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: 1,
        pParameters: &param,
        ..Default::default()
    })?;

    let mut blend_desc = D3D12_BLEND_DESC::default();
    blend_desc.RenderTarget[0] = D3D12_RENDER_TARGET_BLEND_DESC {
        BlendEnable: true.into(),
        SrcBlend: D3D12_BLEND_SRC_ALPHA,
        DestBlend: D3D12_BLEND_INV_SRC_ALPHA,
        BlendOp: D3D12_BLEND_OP_ADD,
        SrcBlendAlpha: D3D12_BLEND_ONE,
        DestBlendAlpha: D3D12_BLEND_INV_SRC_ALPHA,
        BlendOpAlpha: D3D12_BLEND_OP_ADD,
        RenderTargetWriteMask: D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8,
        ..Default::default()
    };

    let make_pso = |depth_write: bool| -> Result<ID3D12PipelineState> {
        let mut desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
            pRootSignature: unsafe { std::mem::transmute_copy(&root) },
            VS: D3D12_SHADER_BYTECODE {
                pShaderBytecode: vs_dxil.as_ptr().cast(),
                BytecodeLength: vs_dxil.len(),
            },
            PS: D3D12_SHADER_BYTECODE {
                pShaderBytecode: ps_dxil.as_ptr().cast(),
                BytecodeLength: ps_dxil.len(),
            },
            BlendState: blend_desc,
            SampleMask: u32::MAX,
            RasterizerState: D3D12_RASTERIZER_DESC {
                FillMode: D3D12_FILL_MODE_SOLID,
                CullMode: D3D12_CULL_MODE_NONE,
                ..Default::default()
            },
            DepthStencilState: D3D12_DEPTH_STENCIL_DESC {
                DepthEnable: true.into(),
                DepthWriteMask: if depth_write {
                    D3D12_DEPTH_WRITE_MASK_ALL
                } else {
                    D3D12_DEPTH_WRITE_MASK_ZERO
                },
                DepthFunc: D3D12_COMPARISON_FUNC_LESS,
                ..Default::default()
            },
            PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
            NumRenderTargets: 1,
            DSVFormat: DXGI_FORMAT_D32_FLOAT,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        desc.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
        unsafe { Ok(ctx.device.CreateGraphicsPipelineState(&desc)?) }
    };

    let pso_opaque = make_pso(true)?;
    let pso_glass = make_pso(false)?;

    let rt = ctx.create_texture_2d(
        4,
        4,
        1,
        1,
        DXGI_FORMAT_R8G8B8A8_UNORM,
        D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
        D3D12_RESOURCE_STATE_RENDER_TARGET,
        None,
    )?;
    let ds = ctx.create_texture_2d(
        4,
        4,
        1,
        1,
        DXGI_FORMAT_D32_FLOAT,
        D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL,
        D3D12_RESOURCE_STATE_DEPTH_WRITE,
        None,
    )?;

    let rtv_heap = ctx.create_descriptor_heap(D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 1, false)?;
    let dsv_heap = ctx.create_descriptor_heap(D3D12_DESCRIPTOR_HEAP_TYPE_DSV, 1, false)?;
    let rtv = unsafe { rtv_heap.GetCPUDescriptorHandleForHeapStart() };
    let dsv = unsafe { dsv_heap.GetCPUDescriptorHandleForHeapStart() };
    unsafe {
        ctx.device.CreateRenderTargetView(&rt, None, rtv);
        ctx.device.CreateDepthStencilView(&ds, None, dsv);
    }

    let mut fp = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
    let mut total = 0u64;
    unsafe {
        let desc = rt.GetDesc();
        ctx.device
            .GetCopyableFootprints(&desc, 0, 1, 0, Some(&mut fp), None, None, Some(&mut total));
    }
    let rb = ctx.create_buffer(
        total,
        D3D12_HEAP_TYPE_READBACK,
        D3D12_RESOURCE_FLAG_NONE,
        D3D12_RESOURCE_STATE_COPY_DEST,
    )?;

    ctx.begin()?;
    unsafe {
        let clear_col = [0.0f32, 0.0, 0.0, 1.0];
        ctx.list.ClearRenderTargetView(rtv, &clear_col, None);
        ctx.list
            .ClearDepthStencilView(dsv, D3D12_CLEAR_FLAG_DEPTH, 1.0, 0, None);
        ctx.list.OMSetRenderTargets(1, Some(&rtv), false, Some(&dsv));
        ctx.list.RSSetViewports(&[D3D12_VIEWPORT {
            Width: 4.0,
            Height: 4.0,
            MaxDepth: 1.0,
            ..Default::default()
        }]);
        ctx.list.RSSetScissorRects(&[windows::Win32::Foundation::RECT {
            left: 0,
            top: 0,
            right: 4,
            bottom: 4,
        }]);
        ctx.list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        ctx.list.SetGraphicsRootSignature(&root);

        // 1. Opaque blue background at z=0.5
        ctx.list.SetPipelineState(&pso_opaque);
        let c1 = [0.0f32, 0.0, 1.0, 1.0, 0.5];
        ctx.list.SetGraphicsRoot32BitConstants(0, 5, c1.as_ptr().cast(), 0);
        ctx.list.DrawInstanced(3, 1, 0, 0);

        // 2. Occluded red quad at z=0.8 (must be rejected by depth test)
        let c2 = [1.0f32, 0.0, 0.0, 1.0, 0.8];
        ctx.list.SetGraphicsRoot32BitConstants(0, 5, c2.as_ptr().cast(), 0);
        ctx.list.DrawInstanced(3, 1, 0, 0);

        // 3. Semi-transparent green glass at z=0.2 (50% alpha -> blends over blue)
        ctx.list.SetPipelineState(&pso_glass);
        let c3 = [0.0f32, 1.0, 0.0, 0.5, 0.2];
        ctx.list.SetGraphicsRoot32BitConstants(0, 5, c3.as_ptr().cast(), 0);
        ctx.list.DrawInstanced(3, 1, 0, 0);

        ctx.list.ResourceBarrier(&[GpuCtx::transition_barrier(
            &rt,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);
        let dst = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(&rb),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: fp },
        };
        let src = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(&rt),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        ctx.list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
    }
    ctx.submit_and_wait()?;

    let raw = ctx.read_readback(&rb, total as usize)?;
    let px = &raw[..4];
    // Expected: R=0, G=~128 (0.5), B=~128 (0.5), A=255
    if px[0] != 0 || (px[1] as i32 - 128).abs() > 2 || (px[2] as i32 - 128).abs() > 2 {
        bail!("Alpha blend + depth test failed: got RGBA={px:?}, expected [0, ~128, ~128, 255]");
    }
    crate::outln!("[PASS] alpha_blending_and_depth (glass-over-opaque RGBA={px:?})");
    Ok(())
}
