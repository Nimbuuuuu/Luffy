# LUFFY Z3 — Reference Repository Comparison

## Upstream Techniques Retained & Adapted (GPL-3.0-or-later)

| Reference Project | Subsystem / Technique | Status in Luffy Z3 |
| --- | --- | --- |
| **Vodka** (`skuza-oss/vodka`) | Core RDNA2->DXIL translator, `settings.rs` block patching, `planes.rs` composition, `submitahead.rs`, `updater/` transactional install & rollback | Base runtime retained; extended with Z3 color pass, DXGI Series S default, and Z3 multi-channel updater |
| **Kelvaroq** (`fablinoo/kelvaroq`) | `drivercache.rs` DXCache working-set trimming, `host/background_threads.rs` NVIDIA D3D thread isolation, `residency.rs` PSO residency tracking | Integrated into `larp-gpu`; `evict_idle_ms` kept `0` by default for zero drop-in stutter |
| **Larp / LarpCity** (`iceboerg00/larp-amd`, PR #5706) | `LARP_SUBMIT_AHEAD`, `thin.rs` deferred command lists | Retained and exposed in `Settings -> Advanced` |
| **VI-Ultrawide** | Viewport/aspect/HUD/FOV/borderless runtime hooks (`crates/larp-ultrawide`) | Retained; wired `LARP_UW_FOV`, `LARP_UW_HUD_SCALE`, `LARP_UW_BORDERLESS`, `LARP_UW_LOADING_ART` + >4K DSR cap |
| **ReVive / DarlingLucia / MiniXS** | Reference behavioral audits from prior Phase 2 comparisons | Precise shader math defaults & barrier synchronization preserved without copying AMD/Linux host paths |
