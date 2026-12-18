# LUFFY Z3 — Graphics Settings & Precedence

## Configuration Precedence

1. Explicit runtime command-line arguments (`--console`, `--stream-budget`, `--card-budget`).
2. Explicit unmanaged user environment overrides (`LARP_PIPELINE_WORKERS`, `LARP_RT_FAST_TRACE`, `LARP_SHADER_OPT`, `LARP_NO_MODS`, `LARP_D3D12_DRED`, etc. pass through whenever Launcher leaves them at default).
3. User Launcher configuration (`launcher-config.json` -> `LaunchOptions`, `SavedProfile`, `Theme`).
4. Selected Graphics Profile (`Xbox Series S Reference`, `Xbox Series X Reference`, `Accuracy First`, `Balanced`, `Performance`, `Low VRAM`, `Experimental`, or saved Custom profiles).
5. Runtime defaults (`DEFAULT_EVICT_IDLE_MS = 0`, precise shader math, hardware RT enabled).

## Launcher-Exposed Categories

- **Graphics**: Profile switcher (7 built-in + unlimited custom profiles + Export/Import JSON), Console profile, Display mode, HDR, Resolution, Ultrawide, VSync/Tearing, FPS cap, Texture detail, First-person FOV, Performance overlay, HDR Paper White / Peak Nits, Ultrawide FOV / HUD / Borderless / Loading art, 11 Post-Display Color Adjustments + Calibration Pattern.
- **Upscaling & Frame Gen**: Upscaler backend (`TAAU`, `DLSS`, `FSR`, `XeSS`), Mode, Ray Reconstruction, Sharpening, Frame Generation, Reflex.
- **Controls**: DualSense input (`Auto` / `Native` / `SDL`), Adaptive triggers, Lightbar, USB Haptics & Gain (`-24..+24 dB`), Touchpad mode, Trigger rumble feel, Raw mouse thread, Hide cursor on pad, Keybinds.
- **Advanced**: DLSS Preset/INT8, RT BVH Fast-Trace / Minimize / Positions pool, FP16 native narrowing, Wide tiles, Async compute, Prepare mode, Lazy pipelines, Idle PSO eviction delay, Preload & In-world workers, CPU core placement, E-core offload, Driver BG threads, DXCache trim, Deferred command lists & threads, Submit-ahead, Memory/Streaming budgets, Audio DSP/Priority/Buffer, Log level, Hitch threshold, Inspector HUD & Anomaly Detector, + 65 raw `settings.ini` engine settings.
