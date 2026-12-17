# Third-Party Notices and Upstream Attribution

**Luffy** (`https://github.com/Nimbuuuuu/Luffy`) is licensed under the **GNU General Public License v3.0 or later (`GPL-3.0-or-later`)** — see [LICENSE](LICENSE).  
This repository contains no proprietary console SDK binaries, copyrighted game files, game assets, keys, or saves.

---

## Upstream Compatibility Runtime Lineage

Luffy builds upon open-source Xbox Series compatibility layer research and contributions under compatible GPL-3.0-or-later terms:

- **[skuza-oss/vodka](https://github.com/skuza-oss/vodka)** (`GPL-3.0-or-later`) — Base compatibility layer, WaveLauncher shell, DXIL shader translation (`larp-shader`), D3D12/DXR backend (`larp-gpu`), Xbox HLE (`larp-hle`), and warm pipeline caching (`warm-manifest-v1.bin` / `VICPSOS1`).
- **LarpCity / `larp` & Tequila / Darner upstream contributors** (`GPL-3.0-or-later`) — Streaming memory pressure model, selective shader preload tiers, dual-queue synchronization, and shader translation refinements.
- **[VictoryX-dev/Revive](https://github.com/VictoryX-dev/Revive)** — Open-source compatibility and runtime instrumentation concepts.
- **[Praisser/DarlingLucia](https://github.com/Praisser/DarlingLucia)** & **[Androtim/MiniXS](https://github.com/Androtim/MiniXS)** — `mimalloc` commit tuning (`mi_option_page_commit_on_demand`), background pipeline concurrency bounds, and DirectStorage threading balance.
- **[VGLALALA/vodka-rdna](https://github.com/VGLALALA/vodka-rdna)** — Adapter policy isolation patterns and DXIL/reflection fixes (preserving guest RDNA2/GFX10 console semantics in Luffy while scoping host execution to Windows x64 + NVIDIA RTX).
- **[fablinoo/kelvaroq](https://github.com/fablinoo/kelvaroq)** (`GPL-3.0-or-later`) — Progressive frame-driven PSO residency & idle eviction (`residency.rs`), lock-free 32-entry `Published` flight range snapshot, bounded `larp-retire` off-submit allocator resets/drops, `< 9 GiB` static BLAS `MINIMIZE_MEMORY` flag, and 8 GB small-card compaction headroom.

---

## Shader Semantics & Graphics Libraries

- **vkd3d-proton & DXVK** (LGPL-2.1-or-later) — Direct3D 12 barrier/sync ordering concepts, descriptor heap layout conventions, and console/PC shader translation semantics credited throughout source comments.
- **AMD FidelityFX SDK / D3D12 Memory Allocator (D3D12MA)** (MIT License, GPUOpen) — Embedded C++ suballocator (`crates/larp-gpu/d3d12ma/`) used by `texheap.rs`.

---

## Rust & Native Dependencies (`Cargo.toml`)

| Component | License | Purpose |
| :--- | :--- | :--- |
| `iced-x86` | MIT | x86-64 instruction decoding in `larp-loader` |
| `mimalloc` (Microsoft) | MIT | High-throughput allocator with on-demand page commit |
| `zlib-rs` | Zlib | SIMD-accelerated deflate/inflate and PNG capture encoding |
| `opus-pure` | BSD-3-Clause | Opus audio decoding |
| `windows` / `windows-sys` | MIT OR Apache-2.0 | Win32, DXGI, Direct3D 12, and DXR bindings |
| `blake3`, `memchr`, `anyhow`, `thiserror`, `clap`, `tracing` | MIT / Apache-2.0 / CC0-1.0 | Core runtime utilities |
| **Tauri v2** & `@tauri-apps/*` | MIT OR Apache-2.0 | **Luffy WaveLauncher** desktop host & IPC |
| **VI-Ultrawide** (`outcome`) | Open Source | Optional ultrawide fix module (`crates/larp-ultrawide`) |

---

## Optional External Redistributables (Downloaded on Demand by User / Packager)

Not committed to source control; fetched from official upstream releases with SHA-256 verification by `scripts/get-runtimes.ps1` and WaveLauncher:

- **Microsoft DirectX 12 Agility SDK (`D3D12Core.dll` 1.620.2)** — Microsoft Software License
- **SDL3 (`SDL3.dll` 3.4.20)** — Zlib License
- **PresentMon (`PresentMon-2.6.1-x64.exe`)** — MIT License (GameTechDev/PresentMon)
- **NVIDIA DLSS / Streamline / Frame Generation & Intel XeSS** — Subject to their respective vendor SDK licenses when enabled by the user
