# Performance Comparison (Luffy Z3.1)

## Synthetic Hardware Measurements (`luffy-gpu-check.exe`, RTX 5060 Laptop GPU, 7899 MiB VRAM)

| Benchmark | Result |
| --- | --- |
| `texture_upload_readback_and_pitch` | PASS (`19x13x3`, `row_pitch=256B`) |
| `format_conversion_and_fp16_fp32` | PASS (`64` elements, `R16G16B16A16_FLOAT` + `float16_t`) |
| `descriptor_indexing_and_uav_sync` | PASS (SM 6.6 `ResourceDescriptorHeap` + UAV RAW barrier) |
| `wave_operations` | PASS (`WaveSize=32`, `WaveActiveSum=528`, `WaveActiveBallot=0x55555555`) |
| `mipmap_sampling` | PASS (`mip0=[1,0,0,1]`, `mip1=[0,1,0,1]`) |
| `alpha_blending_and_depth` | PASS (`glass-over-opaque RGBA=[0, 127, 128, 255]`) |
| `dxr_rayquery_and_tlas_update` | PASS (`tier=12`, `t=2.0->3.5`, `mask_filter=OK`, `shadow=OK`, `refl_dot=1.0000`) |
| `vram_residency_stress` | PASS (`48x64 MiB = 3072 MiB` in `292.3 ms`, `budget=7131 MiB`, `peak=3115.4 MiB`, `after_drop=43.4 MiB`) |

## Live Gameplay Performance

- **Not measured in this session:** Live in-game FPS (average, 1% low, median, P95, P99, max frame time), stutter count, and Series S/X reference image comparisons were not run because authorized live gameplay capture was not executed in this environment.
