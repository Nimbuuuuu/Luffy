# LUFFY Z3 — Test Matrix

| Test Suite / Target | Scope | Latest Verified Status |
| --- | --- | --- |
| `cargo test -p larp-shader --lib` | RDNA2->DXIL translation, `FAST_FP`/`FAST_MUL_LEGACY` opt-in, `LARP_WIDE_TILES` | **PASS** (177 passed, 0 failed, 7 ignored) |
| `cargo test -p larp-gpu --lib` | Barriers, descriptor heap, `planes::ColorAdjust` bypass, anomaly detector, residency | **PASS** (613 passed, 0 failed, 19 ignored) |
| `cargo test --manifest-path launcher\src-tauri\Cargo.toml` | Config round-trip, env var management, updater SemVer/checksums/unpack/rollback | **PASS** (147 passed, 0 failed, 3 ignored) |
| `pnpm.cmd --dir launcher run build` | TypeScript (`tsc --noEmit`) + Vite production bundle | **PASS** (0 errors) |
| `pnpm.cmd --dir launcher test` | UI controls, DualSense/upscaling logic, all 12 locale catalogs | **PASS** (52 passed, 0 failed) |
| `luffy-gpu-check.exe` (RTX 5060 Laptop) | Texture pitch, FP16/32, SM 6.6, Wave32, Mips, Alpha/Depth, DXR RayQuery, PSO/VRAM stress | **PASS** on `aeff4e7` (will re-run on final Z3 build) |
| Live 360p–4K Gameplay & Capture Matrix | Walking, driving, combat, glass, foliage, rain, night, Series S/X parity | **Pending live user playtest** |
