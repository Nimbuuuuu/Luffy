# LUFFY Z3 — Architecture Overview

- **Product**: Luffy Z3 (Windows x64 + NVIDIA RTX D3D12 Xbox Compatibility Runtime & WaveLauncher)
- **Active Branch**: `devlopment`

## Core Components

| Component | Location | Responsibility |
| --- | --- | --- |
| Runtime Host | `apps/larp/` (`Luffy.exe` / `Luffy.Dev.exe`) | Guest executable loader, hooks, resolution/ultrawide orchestration |
| D3D12 & DXR Backend | `crates/larp-gpu/` | Command translation, DXR acceleration structures, deferred lists (`thin.rs`), swapchain composition (`planes.rs`), HDR10 PQ (`hdr.rs`), pipeline cache & residency (`pipeline/make.rs`, `residency.rs`) |
| RDNA2 -> DXIL Translator | `crates/larp-shader/` | Wave32/FP16/IEEE lowering, `shader_opt()` (`FAST_FP`/`FAST_MUL_LEGACY` opt-in), `wide_tiles`, `SWITCHES` cache keying |
| Xbox HLE & Settings | `crates/larp-hle/` | `settings.rs` title block application (`0x6F8`), audio DSP/Opus (`apu.rs`, `audio.rs`), DualSense/mouse input (`gameinput/`), thread placement (`placement.rs`) |
| Ultrawide & Viewport | `crates/larp-ultrawide/` | `uw-options.ini` + `LARP_UW_*` overrides (`LARP_UW_FOV`, `LARP_UW_HUD_SCALE`, `LARP_UW_BORDERLESS`, `LARP_UW_LOADING_ART`), >4K DSR cap (`cap_auto_res`) |
| WaveLauncher | `launcher/` (`Luffy.Launcher.exe`) | Tauri v2 host (`config.rs`, `process.rs`, `updater.rs`), 8 graphics profiles, custom branding/logo/layout, color calibration pass, 12 locales |
| Validator & GPU Check | `apps/luffy-validator/`, `apps/luffy-gpu-check/` | Synthetic D3D12/DXR/PSO/VRAM verification (`luffy-gpu-check.exe`) & telemetry/image comparison (`luffy-validator.exe`) |
