# LUFFY Z3 — Performance Report

## Implemented Performance Architecture

- **Progressive Pipeline Compilation (`crates/larp-gpu/src/pipeline/make.rs` & `residency.rs`)**:
  - `TIER_DRAWN` pipelines compile ahead of unseen neighborhood variants; idle eviction defaults to `DEFAULT_EVICT_IDLE_MS = 0` (off) so revisited streets/cars do not stutter or drop geometry.
  - `Host::submission` (`crates/larp-gpu/src/host.rs`) retains `heapfeed` and `submitzones` diagnostics.
- **CPU & Driver Thread Isolation**:
  - `host/background_threads.rs` isolates NVIDIA `D3D Background Thread*` onto trailing logical cores at below-normal priority (`LARP_DRIVER_BG_THREADS`).
  - `drivercache.rs` trims cold NVIDIA DXCache pages non-blockingly (`LARP_DRIVER_CACHE_TRIM`).
  - `list/thin.rs` + `submitahead.rs` offload command list translation and queue submission (`LARP_DEFER_LISTS`, `LARP_SUBMIT_AHEAD`), configurable in `Settings -> Advanced`.

## Verified Synthetic Hardware Measurements (RTX 5060 Laptop GPU, Driver 32.0.16.2101)

From `luffy-gpu-check.exe` run on `aeff4e7`:
- `Cold PSO (8w)`: 32 PSOs in `4.50 ms` (`7107.8 PSOs/s`), RAM delta `+9.54 MiB`
- `Warm PSO (8w)`: 32 PSOs loaded in `4.34 ms` (`7376.3 PSOs/s`, blob=`20 KiB`)
- `VRAM Residency Stress`: `48 x 64 MiB = 3072 MiB` in `133.8 ms` (`budget=7131 MiB`, `after_drop=43.4 MiB`)

*Live 120-second gameplay PresentMon FPS/P95/P99 captures for walking/driving/combat on Z3 remain to be recorded during user playtesting.*
