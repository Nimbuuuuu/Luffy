# Known Issues & Live Verification Status

This document accurately tracks resolved engineering changes, active open defects, and checks that require interactive live gameplay testing on RTX hardware.

---

## Open Issues & Investigations

### 1. Bug 002: Temporary White Pixelated Screen During Aiming/Throwing (`Pending Live Repro`)
- **Status**: Code-level shader translation safeguard implemented in `crates/larp-shader/src/emit/bitcode.rs` (`may_be_non_finite` extended to `Tan/Acos/Asin/Frc/Sqrt` and recursive multi-hop `Add/Sub/Mul` traversal across fast-math chains); opt-in swapchain `FrameAnomalyProbe` (`LARP_ANOMALY_PROBE=1` / Inspector Anomaly Probe) implemented in `crates/larp-gpu/src/capture.rs` & `inspector.rs`.
- **Remaining Verification**: Because the issue occurred intermittently during manual gameplay (holding a bottle and entering aiming/throwing), it requires live playtesting with **Luffy Inspector + Anomaly Probe** armed to confirm suppression or capture a `bug-<ts>` bundle if another shader site triggers non-finite output.

### 2. Phase 4–7 Gameplay Frame-Time & VRAM Re-Capture (`Pending Post-Patch Live Run`)
- **Status**:
  - Validator PresentMon BOM / CPUStartTime / DisplayedTime parsing fixed and verified against captured CSV telemetry.
  - Adaptive `Pool::Copies` caps (`~507 MiB` on `<10 GiB` DXGI budgets) + fence-safe cold shadow demotion + GPU-work `sendprep` splitting + hybrid P-core `thin` scheduling + compute-first pipeline queue + Inspector manifest stability implemented and unit-tested.
  - Synthetic GPU correctness + D3D12 cold/warm PSO benchmark + 8 GB DXGI residency checks pass on **RTX 5060 Laptop GPU (8 GB VRAM)**.
- **Remaining Verification**: Historical gameplay capture prior to Phases 4–7 recorded 24.4–29.6 FPS (`1,086.9 ms` memory-pressure stall; `24–268.8 ms` `thin_wait_ms` spikes). Controlled 30 FPS stability and pass-by-pass GPU timings under the updated `devlopment` binaries remain unverified until 3 cold + 3 warm launches and 120s gameplay captures are executed in live gameplay.

### 3. PresentMon Direct ETW Captures Require Local Group or UAC Elevation
- **Detail**: Standard non-admin Windows accounts that are not members of `Performance Log Users` require checking **Elevate PresentMon ETW (UAC)** in **Validator -> Overview** (or falling back to runtime JSONL telemetry).

---

## Reporting New Issues

Use the GitHub templates under `.github/ISSUE_TEMPLATE/` and attach:
- A **Luffy Inspector Bug Bundle** (`Ctrl+Shift+F8`) for visual defects, **or**
- A **Luffy Validator Diagnostic Bundle (`.zip`)** for performance, PSO stall, or regression issues.
