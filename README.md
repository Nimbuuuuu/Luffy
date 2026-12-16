# LUFFY

**Luffy** is a Windows 10/11 x64 compatibility runtime and Tauri WaveLauncher engineered specifically for **NVIDIA GeForce RTX** GPUs (Direct3D 12 + Hardware Ray Tracing, target baseline RTX 5060 8 GB VRAM). It is forked from [skuza-oss/vodka](https://github.com/skuza-oss/vodka) and the `larp` Xbox Series compatibility layer (`GPL-3.0-or-later`).

**This repository and its release bundle contain no original game files, game code, game assets, saves, caches, or proprietary SDK binaries.** Supply your own authorized copy of the Xbox Series title. Upstream copyright notices, licenses (`LICENSE`, `licenses/`), and credits are preserved.

---

## Requirements (Windows + NVIDIA RTX Only)

- **OS**: Windows 10 or Windows 11 x64 (x86-64-v3 CPU with AVX2).
- **GPU**: NVIDIA GeForce RTX GPU with **Direct3D 12 Enhanced Barriers**, **Shader Model 6.6**, **Resource Binding Tier 3**, **32-lane waves**, and **Hardware Ray Tracing (DXR Tier 1.1+ / 1.2)**.
- **Direct3D 12 Agility SDK**: `D3D12\D3D12Core.dll` (`1.620.2`, downloaded and SHA-256 verified by `scripts/get-runtimes.ps1`).
- **Launcher**: Microsoft Edge WebView2 Evergreen Runtime (for `Luffy.Launcher.exe`; CLI `Luffy.exe` runs without WebView2).
- **Build Toolchain** (if building from source): Rust `1.98.1` (`rust-toolchain.toml`), Visual Studio Build Tools (C++ x64 + Windows SDK `10.0.26100.0` with `dxc.exe`), Node.js + `pnpm 11`.

---

## How the Unified `dist\Luffy-win64\` Bundle Works

Everything runs from one self-contained directory (`dist\Luffy-win64\`):

| File / Folder | Purpose |
| :--- | :--- |
| `Luffy.Launcher.exe` | Tauri v2 **WaveLauncher** GUI — selects game folder, manages Xbox Accuracy / graphics settings, checks runtimes, prepares shaders, shows logs, and launches `Luffy.exe`. |
| `Luffy.exe` | Main compatibility runtime (`apps/larp`). Emulates Xbox/GDK APIs (`larp-hle`), translates guest Xbox RDNA2/GFX10 shaders to DXIL (`larp-shader`), and executes on host D3D12 + DXR (`larp-gpu`). |
| `luffy-gpu-check.exe` | Standalone Direct3D 12 + DXR + Pipeline Benchmark + 8 GB VRAM stress harness (`apps/luffy-gpu-check`). Validates hardware without game files. |
| `D3D12\D3D12Core.dll` | Microsoft Direct3D 12 Agility SDK `1.620.2` (required by `apps/larp/src/agility.rs` for `ID3D12Device15` byte views). |
| `SDL3.dll` | SDL 3.4.20 controller input support. |
| `shader-replace\` | Compiled HLSL replacement shaders (`.dxil` + `.views` / `.interface` sidecars). Keep beside `Luffy.exe`. |
| `licenses\`, `LICENSE` | GPL-3.0 license and third-party notices (D3D12MA, VI-Ultrawide, SDL3, Microsoft D3D12). |

---

## Quick Start

### 1. Verify Your GPU & Effective Configuration (No Game Files Needed)
From `dist\Luffy-win64\` in PowerShell:
```powershell
.\Luffy.exe config
.\luffy-gpu-check.exe
```
`.\Luffy.exe config` prints your live DXGI GPU, driver version, DXR tier (`Tier 1.1` / `Tier 1.2`), Xbox Accuracy defaults (`upscaler=off`, `frame_gen=off`, `ray_tracing=on`, `frame_rate_cap=30`), cache/data directories, and dependency checks.  
`.\luffy-gpu-check.exe` (or `.\luffy-gpu-check.exe --debug-layer` for D3D12 GPU-Based Validation) runs synthetic D3D12 compute, pitch, wave32, FP16, mipmap, alpha/depth, DXR `RayQuery` + TLAS update, multi-worker `ID3D12PipelineLibrary` cold/warm benchmarks, and 8 GB DXGI VRAM residency stress checks directly on your NVIDIA RTX GPU.

### 2. Launch with the GUI WaveLauncher
Run `Luffy.Launcher.exe` inside `dist\Luffy-win64\`.
- Choose your game directory (`LARP_GAME_DIR`), configure **Xbox Accuracy** (`Ray Tracing: On`, `Upscaler: Off`, `Frame Generation: Off`, `FPS Limit: 30`), and click **Play**.
- Both `Luffy.Launcher.exe` and `Luffy.exe` share the exact same `settings.ini` and `LARP_*` environment configuration under `%LOCALAPPDATA%\larp\`.

### 3. Command Line
```powershell
.\Luffy.exe prepare-shaders "C:\path\to\game"
.\Luffy.exe run --execute --console series-s "C:\path\to\game\Game.exe"
```

---

## Build from Source

See [BUILD_GUIDE.md](BUILD_GUIDE.md) and [PROJECT_STRUCTURE.md](PROJECT_STRUCTURE.md) for full details.

```powershell
# 1. Run workspace checks & tests
cargo test --workspace

# 2. Build release runtime + standalone GPU check
cargo build --release -p larp -p luffy-gpu-check

# 3. Build Tauri WaveLauncher
cd launcher
pnpm install --frozen-lockfile
pnpm build
cd src-tauri
cargo build --release
cd ..\..

# 4. Download & verify D3D12 Agility SDK 1.620.2 + SDL3 into dist\Luffy-win64\
.\scripts\get-runtimes.ps1 -Destination dist\Luffy-win64 -Components D3D12,SDL3 -Confirm:$false
```

---

## Phase 1 & 2 Technical Reports
- [SOURCE_COMPARISON.md](SOURCE_COMPARISON.md) — Function-level comparison across Vodka, ReVive, DarlingLucia, Vodka-RDNA, and Victory-Bogdy
- [RENDERING_AUDIT.md](RENDERING_AUDIT.md) — Split-lighting striping/banding fix (`#2784`), GPU detiling, and D3D12 correctness audit
- [SHADER_CORRECTNESS.md](SHADER_CORRECTNESS.md) — Guest RDNA2/GFX10 preservation, DXC fixes, and Wave32/FP16 validation
- [RAY_TRACING_REPORT.md](RAY_TRACING_REPORT.md) — Tier 1.2 detection and synthetic DXR `RayQuery`/TLAS verification
- [PIPELINE_BENCHMARK.md](PIPELINE_BENCHMARK.md) — Cold vs warm `ID3D12PipelineLibrary` throughput across 1/2/4/8 workers
- [MEMORY_REPORT.md](MEMORY_REPORT.md) — 8 GB RTX 5060 DXGI VRAM budget & WDDM commit measurements
- [PERFORMANCE_REPORT.md](PERFORMANCE_REPORT.md) & [REGRESSION_RESULTS.md](REGRESSION_RESULTS.md)
- [CLEANUP_REPORT.md](CLEANUP_REPORT.md), [ARCHITECTURE.md](ARCHITECTURE.md), [KNOWN_ISSUES.md](KNOWN_ISSUES.md), [CHANGELOG.md](CHANGELOG.md)
