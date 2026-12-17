# Known Issues & Live Verification Status

This document accurately tracks resolved engineering changes, active open defects, and checks that require interactive live gameplay testing on RTX hardware.

---

## Open Issues & Investigations

### 1. Bug 002: Temporary White Pixelated Screen During Aiming/Throwing (`Pending Live Repro`)
- **Status**: Code-level shader translation safeguard implemented in `crates/larp-shader/src/emit/bitcode.rs` (`may_be_non_finite` extended to `Tan/Acos/Asin/Frc/Sqrt` and recursive multi-hop `Add/Sub/Mul` traversal across fast-math chains); opt-in swapchain `FrameAnomalyProbe` (`LARP_ANOMALY_PROBE=1` / Inspector Anomaly Probe) implemented in `crates/larp-gpu/src/capture.rs` & `inspector.rs`.
- **Remaining Verification**: Because the issue occurred intermittently during manual gameplay (holding a bottle and entering aiming/throwing), it requires live playtesting with **Luffy Inspector + Anomaly Probe** armed to confirm suppression or capture a `bug-<ts>` bundle if another shader site triggers non-finite output.

### 2. Phase 4–7 Gameplay Frame-Time, Visual Parity & VRAM Re-Capture (`Pending Post-Patch Live Run`)
- **Status**:
  - Validator PresentMon BOM / CPUStartTime / DisplayedTime parsing fixed and verified against captured CSV telemetry.
  - Progressive frame-driven PSO loading (`lazyPipelines: true` migrated once for `configVersion < 1`), non-dropping world geometry waits (`LARP_PIPELINE_GEOMETRY_AHEAD=0`, `LARP_PIPELINE_EVICT_MS=0` default), `drawn-recent.txt` startup ordering (`LARP_KEEP_DRAWN_RECENT=1`), render-wait worker priority boosting (`LARP_PIPELINE_BOOST=1`), gameplay worker cap `1` + 150 ms wait debounce, default-on `LARP_SUBMIT_AHEAD`, lock-free 32-entry `Published` flight snapshot, and bounded `larp-retire` implemented and unit-tested.
  - Exact console `precise` shadow/water/decal shaders + `WIDE_TILES` + `RAY_ID_READS` + `SHADOW_TILED`, phone-camera readback synchronization (`copyback::item` + `source` + `readback_order`), and unified `hostmem::pool_card_bytes(Pool::Copies)` accounting (`shadow.rs` + `ownedslab.rs` + `before` buffers) implemented.
  - **Xbox Series X vs Series S on 8 GB VRAM (`7.0 GB` DXGI budget) note**: Under native Xbox Series X profile with hardware RT on an RTX 5060 Laptop (8 GB VRAM / `7.0 GB` DXGI budget), combined RT acceleration structures (`~448 MB`), streamed/object textures (`~2.6 GB`), geometry (`~916 MB`), alias pool (`~537 MB`), and `Pool::Copies` exceeds `7.0 GB` (`~6.6 GB` dedicated + `~1.2 GB` shared PCIe spill, reducing FPS to ~21 FPS / heavy WDDM residency paging). On 8 GB cards, use the **Xbox Series S** profile OR enable **DLSS Quality / Balanced** with Series X to stay inside the `7.0 GB` dedicated VRAM budget.
  - Synthetic GPU correctness + D3D12 cold/warm PSO benchmark + 8 GB DXGI residency checks pass via `luffy-gpu-check.exe` on **NVIDIA GeForce RTX 5060 Laptop GPU (8 GB VRAM)** (pending re-run after latest edits).
- **Remaining Verification**:
  - Historical gameplay capture prior to Phases 4–7 recorded 24.4–29.6 FPS (`1,086.9 ms` memory-pressure stall; `24–268.8 ms` `thin_wait_ms` spikes), and a recent 2.5 h pre-patch run hit 52m51s startup compile (`102,232` queued PSOs) and ~20 FPS in dense crowds with `Pool::Copies` reaching `1,073–1,104 MiB`. Controlled cold/warm startup timing and 120s gameplay captures under the updated `devlopment` binaries remain unverified until live gameplay testing runs.
  - **PortWatch Lab (`https://portwatch-vi.xyz/lab/`)**: Could not be automated via the local DevTools MCP bridge because the user runs **Brave** (no Google Chrome installed) while the MCP adapter hardcodes Chrome's `User Data\DevToolsActivePort`. Feature comparison is therefore based on `Luffy` (`9ccd4a6`), `kelvaroq` (`233b89f` / `0.3.1-test.46`), `victory-render-lab` (`aeaee3f`), and public PortWatch summaries.

### 3. PresentMon Direct ETW Captures Require Local Group or UAC Elevation
- **Detail**: Standard non-admin Windows accounts that are not members of `Performance Log Users` require checking **Elevate PresentMon ETW (UAC)** in **Validator -> Overview** (or falling back to runtime JSONL telemetry).

---

## Reporting New Issues

Use the GitHub templates under `.github/ISSUE_TEMPLATE/` and attach:
- A **Luffy Inspector Bug Bundle** (`Ctrl+Shift+F8`) for visual defects, **or**
- A **Luffy Validator Diagnostic Bundle (`.zip`)** for performance, PSO stall, or regression issues.
