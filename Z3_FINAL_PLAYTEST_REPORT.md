# LUFFY Z3 — Final Playtest & Release Readiness Report

## Scope & Status

This report summarizes what has been implemented and verified in code and automated tests on branch `devlopment`, and what still requires live gameplay verification before any merge to `main`.

### Implemented & Automated-Test Verified

1. **RT & Shadow Reliability (`crates/larp-gpu/src/rt.rs`)**:
   - Fixed acceleration-structure placement/compatibility checks (`update_compatible`, `geom_signature`), scratch shortfall recovery via the layer's growable scratch buffer (`resolve_scratch_allocation`), and mixed-batch ordering so downgraded updates and dynamic BLAS/TLAS builds are not silently dropped.
   - Added `RtDiagnosticsSnapshot` (`rt_diagnostics_snapshot()`) distinguishing hardware DXR tier, RT requested/enabled, workload submitted/executed/output consumed, AS counts, and memory usage.
2. **Temporal & Upscaler Consistency (`crates/larp-gpu/src/dlss.rs`, `fsr.rs`, `xess.rs`)**:
   - Enforced consecutive-dispatch history tracking (`reset_history`), gated `NGX.negate_jitter` to DLSS only, and cleared stale upscaler dimensions on context destruction.
3. **Luffy Vision & Local MCP Bridge (`crates/larp-gpu/src/capture/vision.rs`, `apps/luffy-vision/`, `launcher/src/vision.ts`)**:
   - Opt-in rolling capture with configurable intervals (`0`, `1s`, `3s`, `5s` default, `10s`, `30s`), hotkeys (`F1`–`F12`), 6-frame motion sequence burst, asynchronous D3D12 readback, and 8x8 anomaly probing.
   - Standalone `luffy-vision.exe` stdio MCP server exposing 17 read-only diagnostic tools with strict field allowlisting and explicit `--allow-images` consent gating.
4. **WaveLauncher Vision Tab & Signed Updater (`launcher/`)**:
   - Added Vision tab controls, 12-locale UI strings, Ed25519 signed manifest verification, incremental per-file SHA-256 diffing, and installation verification/repair.

### Unverified (Requires Live Gameplay)

- Live gameplay verification of vehicle, NPC, foliage, and player shadows on Series S and Series X profiles.
- Live frame-time stability (30 FPS target with hardware RT enabled, without mandatory DLSS/FG) and low-resolution (720p/900p/1080p) movement clarity in-game.
- Live end-to-end signed HTTPS update download from a published GitHub release.
