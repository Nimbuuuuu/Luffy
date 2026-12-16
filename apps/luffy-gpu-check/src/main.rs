mod bench;
mod correctness;
mod d3d;
mod dxr;

use anyhow::Result;
use d3d::GpuCtx;

fn run_suite(debug_layer: bool) -> Result<()> {
    let ctx = GpuCtx::new(debug_layer)?;
    println!(
        "=== Luffy GPU Check ===\n\
         Adapter : {}\n\
         Driver  : {}\n\
         VRAM    : {} MiB\n\
         DXR Tier: {} | SM 6.6: {} | WaveMin: {} | DebugLayer: {}",
        ctx.adapter_name,
        ctx.driver_version,
        ctx.dedicated_vram_bytes >> 20,
        ctx.raytracing_tier,
        ctx.sm_6_6,
        ctx.wave_lane_min,
        debug_layer
    );
    correctness::run_all(&ctx)?;
    dxr::run_all(&ctx)?;
    bench::run_pipeline_benchmark(&ctx)?;
    bench::run_vram_stress(&ctx)?;
    println!("=== ALL GPU CHECKS PASSED ===");
    Ok(())
}

fn main() -> Result<()> {
    let debug_layer = std::env::args().any(|a| a == "--debug-layer")
        || std::env::var_os("LUFFY_D3D12_DEBUG").is_some_and(|v| v == "1");
    run_suite(debug_layer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_correctness_dxr_pipeline_and_vram_suite() {
        run_suite(false).expect("GPU correctness/DXR/benchmark suite failed");
    }
}
