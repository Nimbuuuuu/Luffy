use std::sync::Arc;
use std::time::Instant;

use anyhow::{Result, bail};
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{HSTRING, Interface};

use crate::d3d::GpuCtx;

pub fn run_pipeline_benchmark(ctx: &GpuCtx) -> Result<()> {
    const N: usize = 32;
    let param = D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV,
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            Descriptor: D3D12_ROOT_DESCRIPTOR {
                ShaderRegister: 0,
                RegisterSpace: 0,
            },
        },
    };
    let root = ctx.create_root_sig(&D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: 1,
        pParameters: &param,
        ..Default::default()
    })?;

    // Compile 32 distinct DXIL shaders (timed separately from PSO creation)
    let t_dxc = Instant::now();
    let mut shaders = Vec::with_capacity(N);
    for i in 0..N {
        let src = format!(
            "RWStructuredBuffer<uint> b : register(u0);\n\
             [numthreads(64,1,1)] void main(uint3 id : SV_DispatchThreadID) {{\n\
             uint v = id.x * {}u + {}u; b[id.x] = (v ^ (v >> 3)) + {}u;\n\
             }}",
            i * 7 + 3,
            i * 19 + 1,
            i + 11
        );
        shaders.push(ctx.compile_hlsl(&src, "cs_6_6", &["-O3"])?);
    }
    let dxc_ms = t_dxc.elapsed().as_secs_f64() * 1000.0;
    crate::outln!(
        "[BENCH] DXC pre-compiled {N} cs_6_6 shaders in {dxc_ms:.1} ms ({:.1} shaders/s)",
        N as f64 / (dxc_ms / 1000.0)
    );

    let dev1: ID3D12Device1 = ctx.device.cast()?;
    let shaders = Arc::new(shaders);

    // Cold PSO compilation across 1, 2, 4, 8 workers (fresh root signature & library per run)
    let mut last_lib_blob = Vec::new();
    for workers in [1usize, 2, 4, 8] {
        let mem0 = ctx.memory_snapshot()?;
        let lib: ID3D12PipelineLibrary = unsafe { dev1.CreatePipelineLibrary(&[])? };
        let t0 = Instant::now();
        std::thread::scope(|s| -> Result<()> {
            let chunk = N.div_ceil(workers);
            let mut handles = Vec::new();
            for w in 0..workers {
                let start = w * chunk;
                let end = (start + chunk).min(N);
                if start >= end {
                    continue;
                }
                let shaders = Arc::clone(&shaders);
                let root = root.clone();
                let dev = ctx.device.clone();
                let lib = lib.clone();
                handles.push(s.spawn(move || -> Result<()> {
                    for idx in start..end {
                        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                            pRootSignature: unsafe { std::mem::transmute_copy(&root) },
                            CS: D3D12_SHADER_BYTECODE {
                                pShaderBytecode: shaders[idx].as_ptr().cast(),
                                BytecodeLength: shaders[idx].len(),
                            },
                            ..Default::default()
                        };
                        let pso: ID3D12PipelineState =
                            unsafe { dev.CreateComputePipelineState(&desc)? };
                        let name = HSTRING::from(format!("pso_{idx:02}"));
                        unsafe { lib.StorePipeline(&name, &pso)? };
                    }
                    Ok(())
                }));
            }
            for h in handles {
                h.join().map_err(|_| anyhow::anyhow!("worker panicked"))??;
            }
            Ok(())
        })?;
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let mem1 = ctx.memory_snapshot()?;
        crate::outln!(
            "[BENCH] Cold PSO ({workers}w): {N} PSOs in {elapsed_ms:.2} ms ({:.1} PSOs/s), RAM delta {:+.2} MiB",
            N as f64 / (elapsed_ms / 1000.0),
            mem1.private_commit_mb - mem0.private_commit_mb
        );
        if workers == 8 {
            let size = unsafe { lib.GetSerializedSize() };
            last_lib_blob.resize(size, 0);
            unsafe {
                lib.Serialize(&mut last_lib_blob)?;
            }
        }
    }

    // Warm PSO load from serialized ID3D12PipelineLibrary across 1, 2, 4, 8 workers
    let blob = Arc::new(last_lib_blob);
    for workers in [1usize, 2, 4, 8] {
        let lib: ID3D12PipelineLibrary = unsafe { dev1.CreatePipelineLibrary(&blob)? };
        let t0 = Instant::now();
        std::thread::scope(|s| -> Result<()> {
            let chunk = N.div_ceil(workers);
            let mut handles = Vec::new();
            for w in 0..workers {
                let start = w * chunk;
                let end = (start + chunk).min(N);
                if start >= end {
                    continue;
                }
                let shaders = Arc::clone(&shaders);
                let root = root.clone();
                let lib = lib.clone();
                handles.push(s.spawn(move || -> Result<()> {
                    for idx in start..end {
                        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                            pRootSignature: unsafe { std::mem::transmute_copy(&root) },
                            CS: D3D12_SHADER_BYTECODE {
                                pShaderBytecode: shaders[idx].as_ptr().cast(),
                                BytecodeLength: shaders[idx].len(),
                            },
                            ..Default::default()
                        };
                        let name = HSTRING::from(format!("pso_{idx:02}"));
                        let _pso: ID3D12PipelineState =
                            unsafe { lib.LoadComputePipeline(&name, &desc)? };
                    }
                    Ok(())
                }));
            }
            for h in handles {
                h.join().map_err(|_| anyhow::anyhow!("worker panicked"))??;
            }
            Ok(())
        })?;
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        crate::outln!(
            "[BENCH] Warm PSO ({workers}w): {N} PSOs loaded in {elapsed_ms:.2} ms ({:.1} PSOs/s, blob={} KiB)",
            N as f64 / (elapsed_ms / 1000.0),
            blob.len() >> 10
        );
    }

    Ok(())
}

pub fn run_vram_stress(ctx: &GpuCtx) -> Result<()> {
    let base = ctx.memory_snapshot()?;
    let target_alloc_mb = (base.vram_budget_mb * 0.45).clamp(256.0, 3072.0);
    let chunk_mb = 64u64;
    let chunks = (target_alloc_mb as u64 / chunk_mb).max(4) as usize;

    let mut buffers = Vec::with_capacity(chunks);
    let t0 = Instant::now();
    for _ in 0..chunks {
        buffers.push(ctx.create_buffer(
            chunk_mb << 20,
            D3D12_HEAP_TYPE_DEFAULT,
            D3D12_RESOURCE_FLAG_NONE,
            D3D12_RESOURCE_STATE_COMMON,
        )?);
    }
    let peak = ctx.memory_snapshot()?;
    let alloc_ms = t0.elapsed().as_secs_f64() * 1000.0;

    // Wait on fence and release all stress buffers
    ctx.wait_idle()?;
    drop(buffers);
    ctx.wait_idle()?;
    let after = ctx.memory_snapshot()?;

    if after.vram_used_mb > peak.vram_used_mb + 32.0 {
        bail!("VRAM did not release after fence-gated drop");
    }
    crate::outln!(
        "[PASS] vram_residency_stress ({}x{} MiB = {} MiB in {:.1} ms): budget={:.0} MiB, \
         base={:.1} MiB -> peak={:.1} MiB -> after_drop={:.1} MiB (shared={:.1} MiB, ws={:.1} MiB, private={:.1} MiB)",
        chunks,
        chunk_mb,
        chunks as u64 * chunk_mb,
        alloc_ms,
        peak.vram_budget_mb,
        base.vram_used_mb,
        peak.vram_used_mb,
        after.vram_used_mb,
        peak.shared_used_mb,
        peak.working_set_mb,
        peak.private_commit_mb,
    );
    Ok(())
}
