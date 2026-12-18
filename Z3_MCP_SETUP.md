# Luffy Vision MCP

The bridge reads stored game snapshots over local stdio. It cannot change settings, edit files, start capture or connect to a service. A client can send results to its AI provider. Only connect clients you trust.

## Connect

1. In WaveLauncher, select Luffy.exe. Open Vision and choose Start monitoring. Capture a frame during play or wait for the configured interval.
2. Choose Connect local AI agent. Copy the generated configuration into your MCP client. For clients using an existing mcpServers object, add only the luffy-vision entry. Restart the client.
3. Ask for get_runtime_status and get_recent_frames. Compare timestamps with your session. Stopping capture leaves stored frames readable.
4. To share gameplay pixels, explicitly choose Allow gameplay images and generate config. This adds --allow-images. Anyone using that client can retrieve retained captures, including earlier sessions. To revoke access, remove the flag and restart the server. Disable the server in the client to revoke telemetry access too.

Example for an installation at C:\Games\Luffy

```json
{
  "mcpServers": {
    "luffy-vision": {
      "command": "C:\\Games\\Luffy\\luffy-vision.exe",
      "args": ["--dir", "C:\\Games\\Luffy\\vision"]
    }
  }
}
```

The server uses --dir, then LARP_VISION_DIR, then the vision folder beside its executable. Use a dedicated local directory owned by your account. Use --max-image-mib to adjust the per-call PNG limit from 1 to 64 MiB. The default is 32 MiB.

## Inspect a bug

Mark the frame using your configured Vision hotkey. Record a motion sequence and choose Analyze rendering. Ask your agent to follow this procedure.

> Find the latest marked capture. Read its telemetry and the surrounding captures. If I approved images, retrieve those frames. Report frame numbers, timestamps, affected region, observed evidence, confidence and missing measurements. Separate RT command evidence from visibility and image quality. Suggest the next check. Leave my files and settings unchanged.

- get_recent_frames, get_recent_anomalies and get_runtime_logs take an optional limit from 1 to 30, default 10. Logs contain capture events only.
- get_frame_telemetry and get_current_frame accept an optional integer frame number from the newest 120 captures. Without a number they use the newest capture. PNGs arrive as MCP image content.
- get_rt_diagnostics, get_shadow_diagnostics, get_shader_metadata, get_resource_metadata, get_render_pass_timings, get_pipeline_status, get_gpu_memory_status, get_build_information and get_effective_settings use the latest capture. Missing fields or null values mean unknown. A shadow pass name alone cannot establish shadow latency.
- capture_diagnostic_bundle returns a filtered JSON snapshot. Use WaveLauncher to export a ZIP. compare_captured_frames reads the last Validator report. Check its frame number before using it. Changes between moving frames do not establish a rendering bug or console parity.

## Validation

Run `cargo test -p luffy-vision` to exercise the executable over stdio with local fixtures. Checks cover tool discovery, all 17 calls, ordering across sessions, malformed captures, invalid parameters, private field filtering, size limits, consent and image retrieval. The installed Antigravity IDE 1.107.0 CLI advertises --add-mcp. Registration would modify the user profile. No client profile was changed and no live Antigravity session or cloud transfer was tested.
