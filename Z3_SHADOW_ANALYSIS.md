# Z3 shadow review

The code review found three ways to lose or misplace acceleration structures. No matched gameplay capture identifies which of these paths the reported cars, pedestrians or player used.

## Changes

| Risk | Change |
| --- | --- |
| A refit could reserve only the old compacted size before discovering an incompatible layout. A full build could then exceed its span. | Compute the geometry signature during prebuild, including pending transforms. Request full placement for incompatible updates. Recheck compatibility under the map lock and cap writes to the checked range for committed and sparse blocks. |
| Full builds could exceed guest update scratch and drop a caster. | Reserve aligned layer scratch only for short ranges or rehydrates. Retain it on the command list. Count recoveries after recording the DXR command. Allocation failure can still prevent a build. |
| A mixed batch prepared all instance arrays before publishing preceding BLAS mappings. An inter-build barrier came too late to repair the lookup table. | Preserve order and record contiguous levels separately. Order scratch reuse between groups. The next instance pass sees the updated mapping. A homogeneous batch keeps its original vector. |

The BLAS table caches addresses, spans and geometry copy offsets. Its generation changes when these mappings change. A transform-only update can reuse this table. The instance shader still reads the current instance array for each TLAS build. No per-frame rebuild, quality switch or shadow update timer was added.

## What the code identifies

| Path | Evidence and remaining check |
| --- | --- |
| Raster and depth | `pipeline/host.rs` and `pipeline/make.rs` keep zero-color depth passes synchronous. `pipeline/samplers.rs` primes static sampler order. `emit/lower.rs` lowers comparison samples to SampleCmp or SampleCmpLevelZero. Check actual cascade dimensions, atlas coordinates, light matrices, PCF taps, alpha discard, bias and receiver depth in a draw capture. |
| Screen space | `emit/by_hash/code.rs` identifies full-resolution `eb9a057a81d18c42` and checkerboard `e6ac855a4cddb16d` atlas reads. Neither identifies a distinct contact shadow contribution by itself. |
| Ray queries | `bvh.rs` lists mixed `0873f80dd84a3c5c`, checkerboard `559d9f0184e15fe3` and distant temporal upsample `17829ac71aab4e8d`. `shaders/replace/trace_shadow_rays.hlsli` selects a per-light heap view or fixed TLAS and evaluates candidates. Check empty bindings, dropped requests, nonopaque geometry and instance masks for each caster. |
| Indirect light and history | Irradiance cache and probe programs also issue queries. AS activity alone cannot distinguish them from direct shadow traces. Ambient occlusion, contact shadows, reflected light, denoiser inputs and reflection history require pass and buffer attribution. |

## Reading Vision evidence

Vision samples RT data on its worker. Treat these values as session evidence near the capture time. The counters do not timestamp an individual shadow.

- Hardware support requires the runtime's DXR tier 1.1. Before initialization it is unknown. Off mode can initialize an empty TLAS while remaining disabled.
- BLAS and TLAS totals count recorded operations. Table generation tracks mapping changes. Memory is the sum of mapped AS sizes, excluding scratch and backing slack.
- Submission requires a sent native list with an AS write, including copies. Execution requires completion of its queue fence. A removed device's sentinel cannot prove completion. Neither result proves a shadow ray reached a pixel.
- `programs_since_report` samples shader hashes and binding counts since the diagnostic report reset. Instrumented candidate sites provide a separate lane sample. Counters can wrap. Other sites have no lane evidence.
- Output consumption and visual verification stay unknown until a later pass and matched reference establish them.

## Live checks still required

Record a stationary camera with one moving caster, then repeat with a moving camera and static caster. Cover cars, pedestrians, player and foliage independently. Trace the first divergence from depth atlas or instance transform through visibility, temporal history and composite. Use actual frame timestamps to measure shadow lag. Compare the same route and lighting against the last visually correct build and matched console output. No first incorrect gameplay pass, frame delay, console score or FPS improvement has been established.
