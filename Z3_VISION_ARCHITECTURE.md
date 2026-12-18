# LUFFY Z3 — Vision Architecture

## Overview

Luffy Vision extends the existing GPU readback and anomaly detection infrastructure (`crates/larp-gpu/src/capture.rs`, `crates/larp-gpu/src/inspector.rs`) without duplicating telemetry or screenshot pipelines.

## Components

1. **Runtime Rolling Capture (`crates/larp-gpu/src/capture/vision.rs`)**:
   - Opt-in via `<vision_dir>/control.json` (`enabled: true`), written by WaveLauncher.
   - Polls control state every 250 ms on a dedicated `vision-control` thread and supports configurable intervals (`0` = manual, `1s`, `3s`, `5s` default, `10s`, `30s`), configurable hotkeys (`F1`–`F12`, default `F8`), and bounded retention (`1`–`120` frames, default `30`, capped at `512 MiB`).
   - Supports single manual captures (`capture` trigger file), 6-frame consecutive motion sequences (`sequence` trigger file), and hotkey bug marks (`mark(down)`).
   - Uses asynchronous D3D12 readback (`host.rs`) and encodes PNG + JSON pairs atomically via `.part` temp files on a bounded `vision-write` worker thread so the main render thread is never stalled.
   - Runs `analyze_anomaly_grid` (`8x8` probe) and attaches `rt_diagnostics_snapshot()` (`crates/larp-gpu/src/rt.rs`), telemetry samples, GPU pass summaries, effective settings, and `build_id`.

2. **Local Stdio MCP Server (`apps/luffy-vision/`)**:
   - Standalone binary `luffy-vision.exe` communicating over JSON-RPC 2.0 stdio (`--dir`, `LARP_VISION_DIR`, `--allow-images`, `--max-image-mib`).
   - Exposes 17 read-only diagnostic tools: `get_runtime_status`, `get_effective_settings`, `get_current_frame`, `get_recent_frames`, `get_frame_telemetry`, `get_shadow_diagnostics`, `get_rt_diagnostics`, `get_pipeline_status`, `get_gpu_memory_status`, `get_render_pass_timings`, `get_recent_anomalies`, `get_runtime_logs`, `get_resource_metadata`, `get_shader_metadata`, `capture_diagnostic_bundle`, `compare_captured_frames`, and `get_build_information`.
   - Enforces strict field allowlisting (`clean()` in `diagnostics.rs`), omitting installation paths, free text, raw logs, and credentials, and requires explicit `--allow-images` consent before returning PNG payloads.

3. **WaveLauncher Vision Tab (`launcher/src/vision.ts`, `launcher/src-tauri/src/vision.rs`)**:
   - Provides Start/Stop monitoring, Capture current frame, Record motion sequence, Analyze rendering, Inspect ray tracing, Export diagnostic bundle, and Connect local AI agent (with separate explicit image-sharing consent).
