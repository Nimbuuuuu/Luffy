# Confirmed Defects (Luffy Z3.1)

Baseline: `devlopment` @ `bef4a40` (tagged `z3.1-baseline`), `rustc 1.98.1`, `NVIDIA GeForce RTX 5060 Laptop GPU` (Driver `32.0.16.2101`, VRAM `7899 MiB`, DXR Tier `12`).

1. **`LARP_CLASSIFIER_UINT` forced AMD `R32_UINT` path on empty/default/invalid values (`crates/larp-shader/src/emit/by_hash.rs:498-504`):**
   - `classifier_uint()` used `.map(|v| !matches!(v.trim(), "0" | "off"))`, which evaluated empty `""`, `"default"`, `"auto"`, `"false"`, and invalid strings as `Some(true)`, forcing `uint_buffer: Some((4, 480))` on NVIDIA RTX GPUs (documented to break tiled shadows on RTX 5060).
2. **`waits_for_all()` `OnceLock` initialization race (`crates/larp-gpu/src/pipeline/make.rs:965-976`):**
   - `waits_for_all()` cached `HEARTBEAT.load(Ordering::Relaxed) != 0` inside a `static ON: OnceLock<bool>`. If evaluated before `feed_watchdog_at()`, it permanently cached `false` for the entire process lifetime.
3. **`LARP_WAIT_PIPELINES=1` ignored when `waits_for_all()` was false (`crates/larp-gpu/src/pipeline/make.rs:899-905`):**
   - `wait_all_graphics()` (`LARP_WAIT_PIPELINES=1`) was only checked inside `else if waits_for_all()`, so setting `LARP_WAIT_PIPELINES=1` had no effect whenever `waits_for_all()` returned `false`.
4. **Wide-tile coordinate packing boundary (`crates/larp-shader/src/wide_tiles.rs:42-48`):**
   - `wide_tiles::word(x, y, flags)` encodes 9-bit `x` (`0..=511`) and 8-bit `y` (`0..=255`). Tile coordinates with `y >= 256` (e.g., `2160 / 8 = 270` if 8px vertical tiles were used at 4K) overflow into bit 16 (`flags`).
5. **Rendering contract stage gap (`crates/larp-gpu/src/validator.rs`):**
   - Validator telemetry lacked an explicit 11-stage contract distinguishing API submission (`Submitted`) from fence-verified completion (`Completed`) and downstream consumption (`Consumed`).
