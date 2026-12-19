# Regression Results (Luffy Z3.1)

Executed on `devlopment` (baseline `bef4a40`, `rustc 1.98.1`):

| Suite | Result |
| --- | --- |
| `cargo test -p larp-gpu --lib` | `605 passed; 0 failed; 19 ignored` |
| `cargo test -p larp-shader --lib` | `179 passed; 0 failed; 7 ignored` |
| `cargo test -p larp` | `73 passed; 0 failed; 1 ignored` (unit) + `2 passed; 0 failed` (`shader_output`) |
| `cargo test -p luffy-validator` | `19 passed; 0 failed` |
| `cargo test -p luffy-vision` | `3 passed; 0 failed` (`tests/stdio.rs`) |
| `cargo test --manifest-path launcher\src-tauri\Cargo.toml` | `153 passed; 0 failed; 2 ignored` |
| `pnpm.cmd --dir launcher test` | `56 passed; 0 failed` |
| `dist\Luffy-win64\luffy-gpu-check.exe` | `=== ALL GPU CHECKS PASSED ===` (RTX 5060 Laptop GPU, Driver `32.0.16.2101`, DXR Tier `12`) |

## Tests Not Performed
- Live gameplay captures (static/moving scenes, foliage, vehicles, NPCs, 640x360 to 3840x2160, cold vs. warm cache comparison, and Series S/X reference image comparison).
- Hardware-ignored D3D12 enhanced barrier readback test (`copyback::readbacks::tests::readback_write_ranges_on_hardware`) and unpacked game container DXIL tests (`heat_haze_containers_validate_with_dxil`).
