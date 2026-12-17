![Luffy](.github/assets/luffy-banner.png)

# LUFFY

**Luffy** is an independent Xbox Series compatibility runtime, developer diagnostics companion, and **WaveLauncher** suite targeting **Windows 10/11 x64** with **NVIDIA GeForce RTX GPUs** (`Direct3D 12`, `Enhanced Barriers`, `Shader Model 6.6`, and hardware `DXR Tier 1.1+`), while preserving guest console **RDNA2 / GFX10** shader and texture semantics internally.

> **Legal & Distribution Notice:** This repository contains no original console OS files, proprietary SDK redistributables, copyrighted game assets, encryption keys, or user saves. Provide your own authorized game dump. Upstream GPL-3.0-or-later and third-party attributions are documented in [LICENSE](LICENSE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

---

## System Requirements

| Component | Requirement |
| :--- | :--- |
| **OS** | Windows 10 22H2+ or Windows 11 x64 (`x86-64-v3` CPU with AVX2/FMA) |
| **GPU** | NVIDIA GeForce RTX GPU supporting **Direct3D 12 Enhanced Barriers**, **SM 6.6**, **Resource Binding Tier 3**, **32-lane waves**, and **DXR Tier 1.1+** (target baseline: **RTX 5060 8 GB VRAM**) |
| **Memory** | 16 GB+ System RAM (Windows Pagefile set to **System Managed** with 20+ GB free disk headroom recommended for shader/PSO compilation) |
| **Runtimes** | `D3D12\D3D12Core.dll` (`1.620.2`), `SDL3.dll` (`3.4.20`), Microsoft Edge WebView2 Evergreen Runtime (GUI launcher only) |

---

## Components (`dist\Luffy-win64\`)

| Component | Role |
| :--- | :--- |
| **Luffy WaveLauncher** (`Luffy.Launcher.exe`) | Tauri v2 desktop launcher managing paths, Xbox Accuracy defaults, runtime verification, shader preparation, live logs, and embedded **Validator** / **Inspector** tabs. |
| **Luffy Core** (`Luffy.exe`) | Production compatibility runtime (`larp-core`, `larp-hle`, `larp-shader`, `larp-gpu`, `larp-game`). |
| **Luffy Dev** (`Luffy.Dev.exe`) | Diagnostics-enabled runtime (`--features diagnostics`) supporting extended target dumps and deep GPU telemetry. |
| **Luffy Validator** (`luffy-validator.exe`) | CLI & GUI validation suite for synthetic D3D12/DXR verification, PresentMon performance capture, `VICPSOS1` pipeline analysis, image SSIM/PSNR comparison, and regression diffs. |
| **Luffy GPU Check** (`luffy-gpu-check.exe`) | Standalone Direct3D 12, DXR `RayQuery` + TLAS, `ID3D12PipelineLibrary` cold/warm benchmark, and 8 GB DXGI VRAM residency verifier. |
| **Luffy Inspector** | Opt-in zero-overhead-when-off playtesting companion (`Ctrl+Shift+F8..F11` conflict-safe hotkeys, 30-second rolling telemetry & sanitized input ring buffers, anomaly detectors, swapchain bug bundles). |

---

## Graphics Profiles & Accuracy Defaults

Luffy separates generic runtime execution from title-specific compatibility hooks (`crates/larp-game`) and exposes consistent settings across CLI and WaveLauncher:

- **Xbox Accuracy (Default Baseline):** Hardware ray tracing **On**, original console reconstruction / TAAU preserved, **DLSS Off**, **Frame Generation Off**, **FPS Limit 30**, full texture fidelity (`TextureDetail = Ultra`, adaptive distance pressure only when DXGI VRAM headroom requires).
- **Luffy Native Test Mode:** Native 1:1 internal render resolution for controlled developer regression comparisons.
- **Luffy Performance (Optional):** Optional NVIDIA DLSS / Frame Generation enhancements (excluded from baseline Xbox parity measurements).

---

## Installation & Verification (No Game Files Required to Verify GPU/Pipelines)

1. Extract the standalone `Luffy-win64` release bundle to a clean folder on Windows x64 (keep `D3D12\D3D12Core.dll`, `SDL3.dll`, and `shader-replace\` next to `Luffy.exe`).
2. Run hardware and configuration verification from PowerShell inside `Luffy-win64\`:
   ```powershell
   .\Luffy.exe config
   .\luffy-gpu-check.exe --debug-layer
   .\luffy-validator.exe run --mode standalone --bench-pipelines
   ```
3. Launch **`Luffy.Launcher.exe`**, select your authorized game folder in **Settings**, confirm **PC Setup** checks are green, and click **Play**.

---

## Using Luffy Inspector & Validator

1. Open **Luffy WaveLauncher** -> **Validator -> Inspector** and click **Arm Inspector for Play** (leaves normal gameplay uninstrumented when disarmed).
2. During gameplay, use the conflict-safe default developer chords (chosen so bare `F6..F10` runtime/menu/passrec bindings are untouched):
   - **`Ctrl+Shift+F8`**: Capture Bug Bundle (swapchain/scene `screenshot.png` + 30s telemetry + sanitized inputs + GPU passes + logs -> `inspector\bundles\bug-<ts>\`)
   - **`Ctrl+Shift+F9`**: Pause/Resume rolling performance recording
   - **`Ctrl+Shift+F10`**: Drop named gameplay scene marker
   - **`Ctrl+Shift+F11`**: Export diagnostic bundle (`inspector\bundles\diag-<ts>\`)
3. For AI-assisted analysis or scripted CI checks:
   ```powershell
   .\luffy-validator.exe inspector --json
   ```

---

## Building from Source

See [BUILD_GUIDE.md](BUILD_GUIDE.md) for full toolchain prerequisites, incremental vs clean build steps, and single-command release packaging via `.\scripts\package-luffy.ps1`.

---

## Known Issues & Unverified Checks

See [KNOWN_ISSUES.md](KNOWN_ISSUES.md) for verified open bugs, unverified interactive gameplay checks requiring live playtest sessions, and issue-reporting links.

main credits to vodka and their creditors
