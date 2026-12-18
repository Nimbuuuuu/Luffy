# LUFFY Z3 — Pixel Accuracy & Color Science Report

## Color Pipeline (`crates/larp-gpu/src/planes.rs`, `crates/larp-gpu/src/hdr.rs`)

- **Reference / Accuracy Default**: When all 11 `ColorAdjust` fields are at neutral defaults (`brightness=0.0`, `contrast=1.0`, `saturation=1.0`, `gamma=1.0`, `exposure=0.0`, `temperature=0.0`, `tint=0.0`, `vibrance=0.0`, `black_level=0.0`, `white_level=1.0`, `sharpen=0.0`), `planes::color_adjust_active()` returns `false`. `host.rs` executes a direct `CopyResource(&back, copy_src)` with zero extra shader math or barriers, and `planes::record` skips color grading on both scene and UI planes.
- **HDR10 UI Plane Conversion**: Only UI planes (`flags & 2`) convert premultiplied sRGB -> linear Rec.709 -> Rec.2020 -> ST.2084 PQ (`paper_white_nits`) without double-gamma.
- **Optional Post-Display Color Adjustments**: Non-neutral adjustments enable `flags & 4` only on `!blend` scene planes (`host.rs` and `dlssfg.rs`), applying 5-tap contrast-adaptive sharpening, linear EV exposure, white balance, black/white level remapping, contrast around `0.18`, vibrance/saturation, lift, and display gamma.
- **Display Calibration Pattern**: Built into WaveLauncher (`Settings -> Graphics -> Color Calibration & Post-Display`) with a 16-step grayscale ramp, 8 primary/secondary bars, 1%–5% / 95%–99% clipping steps, and 2.2 gamma checkerboard.

## Shader Precision (`crates/larp-shader/`)

- `FAST_FP` and `FAST_MUL_LEGACY` remain opt-in (`parse_shader_opt(None)` uses precise IEEE math, verified by `fast_legacy_mul_requires_opt_in` and `fast_fp_requires_opt_in`).
- Added `LARP_WIDE_TILES` to `larp_shader::SWITCHES` so shader cache invalidates cleanly across wide-tile setting changes.
- `crates/larp-gpu/src/capture.rs::anomaly_tests` validates detection of white/black frames, NaNs, vertical striping, and horizontal banding (`detects_white_black_nan_striping_and_banding_anomalies`).

*Note: Live in-game screenshot/pixel parity against physical Xbox Series S/X capture hardware remains unverified in this workspace (no physical console capture device attached).*
