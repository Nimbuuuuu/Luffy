# LUFFY Z3 — Temporal Rendering & Low-Resolution Analysis

## Findings & Fixes Implemented

1. **Temporal History Reset Consistency (`crates/larp-gpu/src/dlss.rs`, `fsr.rs`, `xess.rs`)**:
   - Added `reset_history(last_success, dispatch, requested)` across DLSS, FSR, and XeSS dispatch paths (`ctx.last_external_success`).
   - Any non-consecutive dispatch index (`last_success + 1 != dispatch`), initial dispatch (`last_success == 0`), or explicit title reset now forces a clean history reset, preventing stale temporal reprojection buffers from ghosting or streaking after skipped/failed frames or dynamic resolution transitions.
   - `destroy_context` now clears `SIZES` (`SIZES.store(0, Relaxed)`), and `SIZES` / `mip_bias::set_scale` are only updated when a dispatch succeeds (`FFX_OK`).
   - `NGX.negate_jitter` is restricted to native DLSS (`ctx.fsr.is_none() && ctx.xess.is_none()`) so FSR and XeSS paths do not receive inverted jitter offsets.

2. **Low-Resolution Texture Mip Bias (`crates/larp-gpu/src/mip_bias.rs`)**:
   - `Mode::AutoSoft` (`log2(render / display)`) remains the default when an upscaler supplies a valid `render / display` ratio via `mip_bias::set_scale`, and stays `0.0` when upscaling is off (`LARP_MIP_BIAS=off` or `Mode::Off` preserves unmodified title sampler biases).
   - Reference presets (`referencePicture()` in `launcher/src/main.ts`, verified by `launcher/tests/vision.test.mjs`) reset `mipBias`, `colorSharpen`, `scaling_mode`, `upscaler`, and `frame_generation` so prior overrides do not carry over into accuracy profiles.

3. **Remaining Live Gameplay Verification**:
   - Static vs. moving camera/vehicle/character sequences at 720p, 900p, 1080p, 1440p, 1600p, and 4K on Series S and Series X profiles still require live runtime captures using Vision's 6-frame motion sequence mode to measure exact temporal convergence and disocclusion behavior in-engine.
