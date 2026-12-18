# LUFFY Z3 — Regression Report

## Verified Unit & Integration Test Results

- **`larp-shader` (`--lib`)**: `177 passed; 0 failed; 7 ignored` (verified after Phase 2 `LARP_WIDE_TILES` cache-key fix).
- **`larp-gpu` (`--lib`)**: `613 passed; 0 failed; 19 ignored` (verified after Phase 2 `dxgi.rs`, `planes.rs`, and `host.rs` updates, including new `neutral_color_adjust_bypasses_shader_math`).
- **`larp-launcher` (Rust backend)**: `147 passed; 0 failed; 3 ignored` (verified after Phase 4/6/8 `config.rs`, `process.rs`, and `updater` updates).
- **WaveLauncher Frontend (`tsc --noEmit && vite build`)**: Compiled cleanly with 0 TypeScript errors.
- **WaveLauncher UI & Localization (`node --test tests/*.test.mjs`)**: `52 passed; 0 failed` across all 12 locale catalogs (`ar`, `de`, `es`, `fr`, `it`, `ko`, `pl`, `pt-BR`, `ru`, `tr`, `zh-CN`, `zh-TW`).

## Unverified / Hardware-Pending Items

- Live 360p–4K gameplay regression runs across static/walking/driving/combat/rain/night/glass scenes on physical RTX 20/30/40/50 cards and matched Xbox Series S/X reference captures.
