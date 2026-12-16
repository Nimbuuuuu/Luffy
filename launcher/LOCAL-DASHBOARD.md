# VODKA Studio

| Screen | Purpose |
| --- | --- |
| Library | Start Story, inspect the selected graphics preset, or open the Low Spec preset and benchmark tools. Solo Sandbox shows its current availability. |
| Settings | Configure installation paths and bindings, console profile, output resolution, upscaler, 20 to 60 FPS target, texture streaming budget, and adaptive or strict pipeline waits. |
| Dev Lab | Run a cold/warm pair on Release or Diagnostics. Compare worker counts, pipeline scheduling, strict waits, quad-mask waits, shader fast math, optional NVIDIA float paths, and title denoisers. |
| Session | Read, copy, or open the log. Each launch records requested fidelity settings. Dev Lab shows the render dimensions and streaming category target when the runtime reports them. |

The library workflow references the Xbox Windows app and AmericasLauncher. VODKA Studio has its own visual design.

## Pipeline measurements

Use Release, Auto workers, Selective, manifest Reuse, and Info logs as the starting point. Run a cold test followed by a warm test with the same settings. Compare time at the render gate, startup queue time, the first heavy frame sample, and dropped draws. The tool uses a fresh game data folder for each run so benchmark launches start from the same state.

Compare Auto with 8 workers for a cold launch on the RTX 5060 laptop. Keep the setting that lowers the wait without hurting frame pacing or increasing dropped draws. Leave Auto as the starting point on low-end PCs. Warm caches and prioritizing required pipelines can reduce stalls without changing the image. The shader preparation tool can reduce translation work. The driver still needs to create uncached pipelines.

For comparisons between implementations, match console preset, output and internal resolution, frame generation, streaming budget or observed texture quality, denoisers, and the scene. Use the dropped draw count and frame-time percentiles alongside average FPS. The first 500+ draws per frame sample measures rendering activity. Time the first response to movement separately if you want a gameplay milestone.

In the December 15 log, the Series S run used DLSS at 960×544 for 1920×1080 output. Auto streaming targeted 2,377 MiB against a 3,977 MiB native pool, scaling individual streaming categories to roughly 60%. Six pipeline workers waited about 70 seconds at the render gate. The first heavy frame sample showed 651 dropped draws per frame. These measurements predate the redesigned launcher.

## Graphics controls and cache reset

- Strict waits use VODKA's LARP_WAIT_PIPELINES switch. Quad-mask variants have a separate wait control. Waiting can add stalls with a cold cache.
- Disable fast FP clears the translator's fast hardware arithmetic and legacy multiply passes. It keeps other configured translator optimizations and disables the optional NVIDIA float paths for that run. It does not impose a precision guarantee on replacement shaders.
- The normal launch keeps the title's denoisers. The Dev Lab bypasses are comparison tools.
- Reset pipeline cache renames the configured VODKA pipelines directory to a timestamped backup. Shader translations and game saves stay in place. The next launch rebuilds pipeline data. Cold benchmarks already create separate caches.
- Solo Sandbox requires a verified world bootstrap and suppression of story mission scripts, objectives, triggers, and calls. The available runtime exposes a story launch. Its Xbox sandbox ID names the platform environment. The launcher shows Solo Sandbox as unavailable and has no multiplayer dependency.

## Picture and scene transitions

Clear picture selects 1080p, DLSS Quality, a 60 FPS target, and hardware ray tracing. Ray Reconstruction is separate and requires explicit DLSS, hardware ray tracing, and the installed denoiser DLL. Keep it off for the DLSS Quality comparison. The log distinguishes an active denoiser switch from fallback to Super Resolution.

Dev Lab reports low-draw transitions from sampled draw counts. This is a timing proxy for scene changes and menus. It cannot identify what color appeared on the display. The logged worst frame interval shows command-list and pipeline waits from that same frame. Watch for the separate Windows memory throttle line. Low commit headroom can slow down even a warm pipeline cache.

Prioritize long render lists is an opt-in scheduler comparison. It changes translation work order and preserves GPU submission order. It does not release the render-phase barrier or skip rendering work.

## Fidelity benchmark preset

The preset uses Series S, 1080p output, DLSS Quality (about 1280×720 internally), a 60 FPS target, hardware ray tracing, original streaming category budgets, and the game's denoisers. Benchmarks disable frame generation and native mods. Shader fast FP and optional NVIDIA float fast paths are disabled. Strict pipeline waits and quad-mask waits make pop-in less likely to skew the rendering comparison. They can introduce stalls that belong in the reported timings.

Normal play can choose Adaptive or Strict under Settings. Memory-based streaming is explicitly labeled. Original title budgets override automatic category scaling on the rebuilt runtime. Explicit MiB targets still scale categories, and the separate GPU memory manager still applies.

Shader math applies to translated shaders. Replacement shaders retain their own accuracy flags. Direct3D dispatch bounds and the runtime's overall work guard still apply. The Diagnostics runtime warns when measured FinalGather work exceeds the four-part dispatch coverage. The warning and reported graphics settings are saved with the run summary. An empty warning field means no warning was reported, not proof that every pass matched the console.

## Series S native 30

Use Library → Series S native 30 or its matching Dev Lab button. This requests the Series S device, 1920×1080 output, the game's 1/1 render-scale option, 30 FPS, hardware RT, VSync, original streaming budgets, original denoisers, and the game's anti-aliasing. It disables third-party upscalers, frame generation, Ray Reconstruction, Reflex, frame warp, and native mods.

Game render scale and third-party upscaler quality are separate settings. Turning off DLSS can leave the title's own temporal upscaling active at its default ratio. The 1/1 setting requests a full-size internal target while keeping the game's anti-aliasing. At 1920×1080 with the game upscaler selected, the runtime also applies its built-in, version-checked render-size bypass in memory. The session log reports whether the patch applied. Choose Game default for Game render scale when matching footage from the console's stock render target. The display refresh rate and sustained render time affect 30 FPS cadence.
