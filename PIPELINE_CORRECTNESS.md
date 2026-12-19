# Pipeline Correctness (Luffy Z3.1)

## Changes in `crates/larp-gpu/src/pipeline/make.rs`

- **Dynamic Watchdog Readiness (`waits_for_all()`):**
  - Replaced `static ON: OnceLock<bool>` with `HEARTBEAT.load(Ordering::Acquire) != 0` paired with `Ordering::Release` in `feed_watchdog_at()` and transition-only logging (`AtomicU8`).
  - Eliminates the initialization race where an early draw/dispatch permanently locked `waits_for_all()` to `false`.
- **`LARP_WAIT_PIPELINES=1` Override (`ready()`):**
  - Updated `ready()` from `else if waits_for_all()` to `else if wait_all_graphics() || waits_for_all()`, ensuring `LARP_WAIT_PIPELINES=1` forces waiting on all non-quad graphics/compute pipelines even when `HEARTBEAT` is 0.
- **Preserved Progressive Compilation & Residency:**
  - `lazyPipelines` progressive compilation, `drawn-recent.txt` startup prioritization, `shared()` compile deduplication, `is_async_geometry()` / `lasting()` / `cull` classification, and `LARP_PIPELINE_GEOMETRY_AHEAD=0` default (no silent dropping of seen world/vehicle geometry) remain intact.

## Synthetic GPU Pipeline Benchmark (`dist\Luffy-win64\luffy-gpu-check.exe`)
- Adapter: `NVIDIA GeForce RTX 5060 Laptop GPU` (Driver `32.0.16.2101`, DXR Tier `12`)
- DXC pre-compiled 32 `cs_6_6` shaders in `1737.4 ms` (`18.4 shaders/s`)
- Cold PSO (1w / 2w / 4w / 8w): `25.36 ms` / `9.98 ms` / `9.29 ms` / `4.71 ms` (`6800.3 PSOs/s` at 8w)
- Warm PSO (1w / 2w / 4w / 8w): `14.19 ms` / `10.40 ms` / `6.17 ms` / `4.65 ms` (`6885.6 PSOs/s` at 8w, `20 KiB` blob)
