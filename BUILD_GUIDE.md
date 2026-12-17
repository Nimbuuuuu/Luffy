# Luffy Build & Reproducible Packaging Guide

## 1. Prerequisites (Windows 10/11 x64)

- **Rust Toolchain**: `1.98.1` (pinned via `rust-toolchain.toml`, target `x86_64-pc-windows-msvc`)
- **Visual Studio Build Tools / Desktop Development with C++**: MSVC x64 compiler (`cl.exe`), `lib.exe`, and **Windows SDK `10.0.26100.0`** (provides `dxc.exe` for compiling `shaders/replace`)
- **Node.js (v20+) & `pnpm` (`11.x`)**: for **Luffy WaveLauncher** frontend (`launcher/`)
- **Internet Access (first runtime fetch only)**: to download & SHA-256 verify `D3D12\D3D12Core.dll` (`1.620.2`) and `SDL3.dll` (`3.4.20`) via `scripts/get-runtimes.ps1`

---

## 2. Verify Source Tree & Automated Tests

```powershell
# Run workspace Rust unit & integration tests
cargo test --workspace

# Run Tauri WaveLauncher frontend tests & TypeScript typecheck
pnpm.cmd --dir launcher test
pnpm.cmd --dir launcher build

# Run WaveLauncher Rust backend tests (after `pnpm build` generates launcher/dist)
cargo test --manifest-path launcher\src-tauri\Cargo.toml
```

---

## 3. Build Individual Targets

```powershell
# Compile release compatibility runtime, Validator, and GPU Check
cargo build --release -p larp -p luffy-validator -p luffy-gpu-check

# Compile diagnostics build (`Luffy.Dev.exe`)
cargo build --profile diag -p larp --features diagnostics

# Compile WaveLauncher frontend + Tauri desktop host
pnpm.cmd --dir launcher build
cargo build --release --manifest-path launcher\src-tauri\Cargo.toml
```

---

## 4. Produce a Verified Standalone `dist\Luffy-win64\` Release Package

```powershell
.\scripts\package-luffy.ps1 -Validate
```

This script:
1. Optionally runs Rust & Launcher tests (`-Validate`).
2. Builds `Luffy.exe`, `Luffy.Dev.exe`, `Luffy.Launcher.exe`, `luffy-validator.exe`, `luffy-gpu-check.exe`, and fresh `shader-replace/*.dxil`.
3. Ensures verified `D3D12\D3D12Core.dll` (`1.620.2`) and `SDL3.dll` (`3.4.20`) are present cleanly via `scripts/get-runtimes.ps1`.
4. Copies `LICENSE`, `THIRD_PARTY_NOTICES.md`, `README.md`, `KNOWN_ISSUES.md`, and `BUILD_GUIDE.md`.
5. Stamps `BUILD_INFO.txt` with exact Git branch/commit SHA and UTC timestamp.
6. Generates `CHECKSUMS.sha256` across all executables and runtime DLLs and audits the output directory to guarantee zero game binaries, saves, or local caches were included.
