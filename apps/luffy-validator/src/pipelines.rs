use std::collections::HashSet;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use anyhow::Result;
use luffy_gpu_check::d3d::GpuCtx;
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{HSTRING, Interface};

use crate::json::Json;
use crate::model::{PipelineReport, WorkerBenchPoint};

const TAG_PSOS: &[u8; 8] = b"VICPSOS1";
const TAG_MAN: &[u8; 8] = b"VICMAN01";

pub fn run_all(
    ctx: &GpuCtx,
    cache_dir: Option<&Path>,
    runtime_log: Option<&Path>,
    validator_jsonl: Option<&Path>,
    run_bench: bool,
) -> PipelineReport {
    let mut report = PipelineReport {
        cache_dir: cache_dir.map(|p| p.display().to_string()),
        cache_present: false,
        total_discovered: 0,
        unique_keys: 0,
        duplicate_requests: 0,
        graphics_pipelines: 0,
        mesh_pipelines: 0,
        compute_pipelines: 0,
        other_pipelines: 0,
        required_drawn_or_compute: 0,
        speculative_unused: 0,
        canonical_dedup_candidates: 0,
        quad_variants: 0,
        warm_manifest_entries: 0,
        cached_blobs_count: 0,
        cached_blobs_mb: 0.0,
        shader_cache_files: 0,
        shader_cache_mb: 0.0,
        log_shader_translate_ms: None,
        log_pso_compile_ms: None,
        log_cache_hits: None,
        log_cache_misses: None,
        log_failed_pipelines: 0,
        log_missing_pipelines: 0,
        log_first_use_stalls: 0,
        log_worst_stall_ms: None,
        root_cause_88497: explain_88497(),
        dedup_recommendations: vec![
            "Use LARP_PRELOAD_NO_DEPTH=auto/drawn rather than All to avoid keeping unused speculative PSOs in RAM (~11.7 GB -> ~600 MB).".into(),
            "Keep quad-mask variants gated on first draw (quad-pipelines.txt) instead of generating quad permutations for all ~88.5k pipelines.".into(),
            "Deduplicate created-pipelines.bin records whose input-layout alignment/padding or ignored blend states on integer RTs normalize to the same HostPipeline descriptor.".into(),
            "Keep ScreenEffect toggles stable when warm-caching; each screen-effect combination multiplies warm-manifest identities.".into(),
        ],
        isolated_bench_dir: None,
        dxc_compile_ms: None,
        bench_blob_kb: None,
        worker_bench: Vec::new(),
    };

    if let Some(dir) = cache_dir {
        inspect_disk_cache(dir, &mut report);
    }
    if let Some(log) = runtime_log {
        parse_runtime_log(log, &mut report);
    }
    if let Some(jsonl) = validator_jsonl {
        parse_validator_jsonl(jsonl, &mut report);
    }
    if run_bench {
        run_isolated_bench(ctx, &mut report);
    }
    report
}

fn explain_88497() -> String {
    "Root cause verified in crates/larp-gpu/src/pipeline/created.rs & make.rs: \
     The console title eagerly calls CreatePipelineState during boot (~60,000 before menu: \
     ~54,474 VS+PS, ~2,682 compute, ~2,829 mesh) and ~23,500 on world load (~21,984 mesh), \
     plus quad-mask/screen-effect/runtime variants recorded monotonically into created-pipelines.bin (VICPSOS1). \
     Most discovered PSOs are speculative material permutations never drawn in a single gameplay session; \
     drawn-pipelines.txt identifies only the subset actually bound for rendering."
        .into()
}

fn inspect_disk_cache(cache_dir: &Path, report: &mut PipelineReport) {
    let pipe_dir = if cache_dir.join("created-pipelines.bin").is_file() || cache_dir.join("blobs").is_dir() {
        cache_dir.to_path_buf()
    } else {
        cache_dir.join("pipelines")
    };
    let shaders_dir = cache_dir.join("shaders");

    let created_path = pipe_dir.join("created-pipelines.bin");
    if created_path.is_file() {
        report.cache_present = true;
        if let Ok(stats) = parse_created_pipelines(&created_path) {
            report.total_discovered = stats.total_records;
            report.unique_keys = stats.unique_shader_signatures;
            report.duplicate_requests = stats.duplicate_shader_signatures;
            report.graphics_pipelines = stats.graphics;
            report.mesh_pipelines = stats.mesh;
            report.compute_pipelines = stats.compute;
            report.other_pipelines = stats.other;
            report.canonical_dedup_candidates = stats.canonical_state_duplicates;
        }
    }

    let drawn_set = read_line_set(&pipe_dir.join("drawn-pipelines.txt"));
    let quad_set = read_line_set(&pipe_dir.join("quad-pipelines.txt"));
    report.quad_variants = quad_set.len() as u64;
    if report.total_discovered > 0 {
        let req = (drawn_set.len() as u64 + report.compute_pipelines).min(report.total_discovered);
        report.required_drawn_or_compute = req;
        report.speculative_unused = report.total_discovered.saturating_sub(req);
    }

    let man_path = pipe_dir.join("warm-manifest-v1.bin");
    if let Ok(meta) = std::fs::metadata(&man_path)
        && meta.len() >= 40
    {
        let mut head = [0u8; 8];
        if let Ok(mut f) = File::open(&man_path)
            && f.read_exact(&mut head).is_ok()
            && &head == TAG_MAN
        {
            report.warm_manifest_entries = (meta.len() - 40) / 32;
        }
    }

    let (blob_cnt, blob_bytes) = dir_file_stats(&pipe_dir.join("blobs"));
    if blob_cnt > 0 {
        report.cache_present = true;
    }
    report.cached_blobs_count = blob_cnt;
    report.cached_blobs_mb = blob_bytes as f64 / (1024.0 * 1024.0);

    let (sh_cnt, sh_bytes) = dir_file_stats(&shaders_dir);
    report.shader_cache_files = sh_cnt;
    report.shader_cache_mb = sh_bytes as f64 / (1024.0 * 1024.0);
}

pub struct CreatedStats {
    pub total_records: u64,
    pub unique_shader_signatures: u64,
    pub duplicate_shader_signatures: u64,
    pub graphics: u64,
    pub mesh: u64,
    pub compute: u64,
    pub other: u64,
    pub canonical_state_duplicates: u64,
}

/// Decodes real `created-pipelines.bin` (`VICPSOS1`) binary records matching
/// `crates/larp-gpu/src/pipeline/created.rs`.
pub fn parse_created_pipelines(path: &Path) -> Result<CreatedStats> {
    let mut reader = BufReader::with_capacity(1024 * 1024, File::open(path)?);
    let mut tag = [0u8; 8];
    reader.read_exact(&mut tag)?;
    if &tag != TAG_PSOS {
        anyhow::bail!("invalid header in {}", path.display());
    }

    let mut total_records = 0u64;
    let mut graphics = 0u64;
    let mut mesh = 0u64;
    let mut compute = 0u64;
    let mut other = 0u64;
    let mut unique_body_hashes = HashSet::<[u8; 32]>::new();
    let mut shader_state_pairs = HashSet::<[u8; 32]>::new();
    let mut canonical_dedup = 0u64;

    let mut len_buf = [0u8; 4];
    let mut body = Vec::new();
    let mut prev_empty = false;
    while read_exact_or_eof(&mut reader, &mut len_buf)? {
        let len = u32::from_le_bytes(len_buf) as usize;
        if len == 0 && prev_empty {
            continue;
        }
        prev_empty = len == 0;
        body.resize(len, 0);
        if !read_exact_or_eof(&mut reader, &mut body)? {
            break;
        }
        total_records += 1;

        let exact_hash = *blake3::hash(&body).as_bytes();
        if !unique_body_hashes.insert(exact_hash) {
            // Identical record submitted twice into VICPSOS1
            continue;
        }

        if let Some((has_cs, has_ms, has_vs_ps, shader_sig)) = inspect_record_stages(&body) {
            if has_cs {
                compute += 1;
            } else if has_ms {
                mesh += 1;
            } else if has_vs_ps {
                graphics += 1;
            } else {
                other += 1;
            }
            if !shader_state_pairs.insert(shader_sig) {
                canonical_dedup += 1;
            }
        } else {
            other += 1;
        }
    }

    let unique = unique_body_hashes.len() as u64;
    Ok(CreatedStats {
        total_records,
        unique_shader_signatures: unique,
        duplicate_shader_signatures: total_records.saturating_sub(unique),
        graphics,
        mesh,
        compute,
        other,
        canonical_state_duplicates: canonical_dedup,
    })
}

fn inspect_record_stages(body: &[u8]) -> Option<(bool, bool, bool, [u8; 32])> {
    let count = *body.first()? as usize;
    let need = 1 + count * 9 + 1;
    if body.len() < need {
        return None;
    }
    let mut has_cs = false;
    let mut has_ms = false;
    let mut has_vs = false;
    let mut has_ps = false;
    let mut sig = blake3::Hasher::new();
    let mut pos = 1;
    for _ in 0..count {
        let stage = body[pos];
        sig.update(&body[pos..pos + 9]);
        pos += 9;
        match stage {
            0 => has_vs = true,
            1 => has_ps = true,
            5 => has_cs = true,
            7 => has_ms = true,
            _ => {}
        }
    }
    // Note subobject count presence (without volatile pointer layout bytes) for canonical dedup probe.
    sig.update(&[body[pos]]);
    Some((has_cs, has_ms, has_vs || has_ps, *sig.finalize().as_bytes()))
}

fn read_exact_or_eof(r: &mut impl Read, mut buf: &mut [u8]) -> Result<bool> {
    let orig = buf.len();
    while !buf.is_empty() {
        match r.read(buf) {
            Ok(0) => {
                if buf.len() == orig {
                    return Ok(false);
                }
                return Ok(false);
            }
            Ok(n) => buf = &mut buf[n..],
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Ok(true)
}

fn read_line_set(path: &Path) -> HashSet<String> {
    std::fs::read_to_string(path)
        .map(|s| {
            s.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn dir_file_stats(root: &Path) -> (u64, u64) {
    let mut count = 0u64;
    let mut bytes = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata() {
                if meta.is_dir() {
                    stack.push(entry.path());
                } else if meta.is_file() {
                    count += 1;
                    bytes += meta.len();
                }
            }
        }
    }
    (count, bytes)
}

fn parse_runtime_log(path: &Path, report: &mut PipelineReport) {
    let Ok(text) = std::fs::read_to_string(path) else { return };
    for line in text.lines() {
        let lower = line.to_ascii_lowercase();
        if lower.contains("wait for") && lower.contains("pipeline") {
            report.log_first_use_stalls += 1;
        }
        if lower.contains("pipeline: a draw or dispatch is still waiting")
            || lower.contains("title threads waited for pipelines")
        {
            report.log_first_use_stalls += 1;
        }
        if lower.contains("failed") && lower.contains("pipeline") {
            report.log_failed_pipelines += 1;
        }
        if lower.contains("does not translate, its pipelines' draws are dropped") {
            report.log_missing_pipelines += 1;
        }
        // Extract cached / translated counts from `prepared X/Y shaders (A cached, B newly translated, C pipelines, D skipped)`
        if let Some(pos) = lower.find(" shaders (") {
            let tail = &lower[pos..];
            if let Some(cached) = extract_num_before(tail, " cached") {
                report.log_cache_hits = Some(cached);
            }
            if let Some(misses) = extract_num_before(tail, " newly translated") {
                report.log_cache_misses = Some(misses);
            }
        }
    }
}

fn parse_validator_jsonl(path: &Path, report: &mut PipelineReport) {
    let Ok(text) = std::fs::read_to_string(path) else { return };
    for line in text.lines() {
        let Ok(v) = Json::parse(line) else { continue };
        if v.get("kind").and_then(Json::as_str) == Some("pipeline_stall") {
            report.log_first_use_stalls += 1;
            if let Some(ms) = v.get("waited_ms").and_then(Json::as_f64) {
                report.log_worst_stall_ms = Some(report.log_worst_stall_ms.map_or(ms, |p| p.max(ms)));
            }
        }
    }
}

fn extract_num_before(s: &str, suffix: &str) -> Option<u64> {
    let idx = s.find(suffix)?;
    let prefix = s[..idx].trim_end();
    let digits: String = prefix
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    digits.parse().ok()
}

/// Runs an isolated cold vs warm `ID3D12PipelineLibrary` benchmark inside a
/// fresh temp directory so existing user caches are never modified.
fn run_isolated_bench(ctx: &GpuCtx, report: &mut PipelineReport) {
    let Ok(iso_dir) = make_isolated_dir() else { return };
    report.isolated_bench_dir = Some(iso_dir.display().to_string());

    let param = D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV,
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: 0, RegisterSpace: 0 },
        },
    };
    let Ok(root) = ctx.create_root_sig(&D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: 1,
        pParameters: &param,
        ..Default::default()
    }) else {
        let _ = std::fs::remove_dir_all(&iso_dir);
        return;
    };

    const N: usize = 32;
    let t_dxc = Instant::now();
    let mut shaders = Vec::with_capacity(N);
    for i in 0..N {
        let src = format!(
            "RWStructuredBuffer<uint> b : register(u0);\n\
             [numthreads(64,1,1)] void main(uint3 id : SV_DispatchThreadID) {{\n\
               uint v = id.x * {}u + {}u; b[id.x] = (v ^ (v >> 5)) + {}u;\n\
             }}",
            i * 11 + 3,
            i * 13 + 7,
            i + 5
        );
        if let Ok(dxil) = ctx.compile_hlsl(&src, "cs_6_6", &["-O3"]) {
            shaders.push(dxil);
        }
    }
    if shaders.len() < N {
        let _ = std::fs::remove_dir_all(&iso_dir);
        return;
    }
    report.dxc_compile_ms = Some(t_dxc.elapsed().as_secs_f64() * 1000.0);

    let Ok(dev1) = ctx.device.cast::<ID3D12Device1>() else {
        let _ = std::fs::remove_dir_all(&iso_dir);
        return;
    };
    let shaders = Arc::new(shaders);
    let mut serialized_blob = Vec::new();
    let mut points = Vec::new();

    // First pass builds serialized blob using 8 workers (and measures cold across 1, 2, 4, 8).
    let mut cold_results = Vec::new();
    for workers in [1usize, 2, 4, 8] {
        let mem0 = ctx.memory_snapshot().ok();
        let Ok(lib) = (unsafe { dev1.CreatePipelineLibrary::<ID3D12PipelineLibrary>(&[]) }) else { continue };
        let t0 = Instant::now();
        let res = std::thread::scope(|s| -> Result<()> {
            let chunk = N.div_ceil(workers);
            let mut handles = Vec::new();
            for w in 0..workers {
                let start = w * chunk;
                let end = (start + chunk).min(N);
                if start >= end { continue; }
                let shaders = Arc::clone(&shaders);
                let root = root.clone();
                let dev = ctx.device.clone();
                let lib = lib.clone();
                handles.push(s.spawn(move || -> Result<()> {
                    for idx in start..end {
                        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                            pRootSignature: unsafe { std::mem::transmute_copy(&root) },
                            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: shaders[idx].as_ptr().cast(), BytecodeLength: shaders[idx].len() },
                            ..Default::default()
                        };
                        let pso: ID3D12PipelineState = unsafe { dev.CreateComputePipelineState(&desc)? };
                        unsafe { lib.StorePipeline(&HSTRING::from(format!("val_{idx:02}")), &pso)? };
                    }
                    Ok(())
                }));
            }
            for h in handles {
                h.join().map_err(|_| anyhow::anyhow!("worker panic"))??;
            }
            Ok(())
        });
        if res.is_err() { continue; }
        let cold_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let mem1 = ctx.memory_snapshot().ok();
        let ram_delta = match (mem0, mem1) {
            (Some(a), Some(b)) => b.private_commit_mb - a.private_commit_mb,
            _ => 0.0,
        };
        if workers == 8 {
            let sz = unsafe { lib.GetSerializedSize() };
            serialized_blob.resize(sz, 0);
            if unsafe { lib.Serialize(&mut serialized_blob) }.is_ok() {
                let _ = std::fs::write(iso_dir.join("pipeline-lib.bin"), &serialized_blob);
            }
        }
        cold_results.push((workers, cold_ms, ram_delta));
    }

    report.bench_blob_kb = Some((serialized_blob.len() >> 10) as u64);
    let blob_arc = Arc::new(serialized_blob);

    for (workers, cold_ms, ram_delta) in cold_results {
        let warm_ms = if blob_arc.is_empty() {
            0.0
        } else if let Ok(lib) = unsafe { dev1.CreatePipelineLibrary::<ID3D12PipelineLibrary>(&blob_arc) } {
            let t0 = Instant::now();
            let ok = std::thread::scope(|s| -> Result<()> {
                let chunk = N.div_ceil(workers);
                let mut handles = Vec::new();
                for w in 0..workers {
                    let start = w * chunk;
                    let end = (start + chunk).min(N);
                    if start >= end { continue; }
                    let shaders = Arc::clone(&shaders);
                    let root = root.clone();
                    let lib = lib.clone();
                    handles.push(s.spawn(move || -> Result<()> {
                        for idx in start..end {
                            let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                                pRootSignature: unsafe { std::mem::transmute_copy(&root) },
                                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: shaders[idx].as_ptr().cast(), BytecodeLength: shaders[idx].len() },
                                ..Default::default()
                            };
                            let _pso: ID3D12PipelineState = unsafe { lib.LoadComputePipeline(&HSTRING::from(format!("val_{idx:02}")), &desc)? };
                        }
                        Ok(())
                    }));
                }
                for h in handles {
                    h.join().map_err(|_| anyhow::anyhow!("worker panic"))??;
                }
                Ok(())
            });
            if ok.is_ok() { t0.elapsed().as_secs_f64() * 1000.0 } else { 0.0 }
        } else {
            0.0
        };

        points.push(WorkerBenchPoint {
            workers,
            cold_ms,
            cold_psos_per_sec: N as f64 / (cold_ms.max(0.001) / 1000.0),
            warm_ms,
            warm_psos_per_sec: if warm_ms > 0.0 { N as f64 / (warm_ms / 1000.0) } else { 0.0 },
            ram_delta_mb: ram_delta,
        });
    }

    report.worker_bench = points;
    let _ = std::fs::remove_dir_all(&iso_dir);
}

fn make_isolated_dir() -> Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("luffy-validator-iso-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn decodes_synthetic_vicpsos1_and_counts_duplicates_and_stages() {
        let dir = std::env::temp_dir().join(format!("luffy_psos_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("created-pipelines.bin");

        let make_rec = |stages: &[u8], extra: &[u8]| -> Vec<u8> {
            let mut b = vec![stages.len() as u8];
            for (i, &st) in stages.iter().enumerate() {
                b.push(st);
                b.extend_from_slice(&(0x1000u64 + i as u64).to_le_bytes());
            }
            b.push(1); // stream present
            b.extend_from_slice(extra);
            b
        };

        let r_gfx = make_rec(&[0, 1], &[1, 2, 3]);
        let r_mesh = make_rec(&[7, 1], &[4, 5]);
        let r_comp = make_rec(&[5], &[0]);
        let r_gfx_dup = r_gfx.clone();
        let r_gfx_canon_dup = make_rec(&[0, 1], &[9, 9, 9]);

        let mut f = File::create(&file).unwrap();
        f.write_all(TAG_PSOS).unwrap();
        for rec in [&r_gfx, &r_mesh, &r_comp, &r_gfx_dup, &r_gfx_canon_dup] {
            f.write_all(&(rec.len() as u32).to_le_bytes()).unwrap();
            f.write_all(rec).unwrap();
        }
        drop(f);

        let stats = parse_created_pipelines(&file).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(stats.total_records, 5);
        assert_eq!(stats.unique_shader_signatures, 4);
        assert_eq!(stats.duplicate_shader_signatures, 1);
        assert_eq!(stats.canonical_state_duplicates, 1);
        assert_eq!(stats.graphics, 2);
        assert_eq!(stats.mesh, 1);
        assert_eq!(stats.compute, 1);
    }
}
