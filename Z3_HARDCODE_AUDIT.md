# LUFFY Z3 — Hardcode Audit

## Fixed / Replaced Hardcodes

| Subsystem | Original Hardcoded Behavior | Z3 Resolution |
| --- | --- | --- |
| `crates/larp-gpu/src/dxgi.rs` | `display_size()` fell back to `(3840, 2160)` whenever `TITLE_OUTPUT` and `LARP_RESOLUTION` were unset | Added `default_profile_size()` inspecting `--console` / `LARP_CONSOLE` (`series-s` -> `1920x1080`, `series-x` -> `3840x2160`) |
| `crates/larp-shader/src/lib.rs` | `LARP_WIDE_TILES` was omitted from `larp_shader::SWITCHES` | Added `"LARP_WIDE_TILES"` to `SWITCHES` so DXIL/PSO caches key cleanly |
| `crates/larp-shader/src/emit/mod.rs` (`3c59749`) | `FAST_FP` and `FAST_MUL_LEGACY` were enabled when `LARP_SHADER_OPT` was unset | Precise IEEE math is default; approximate math requires explicit `LARP_SHADER_OPT` bitmask |
| `crates/larp-hle/src/settings.rs` (`3c59749`) | Subsequent settings updates could silently drift from initial output resolution | Enforced consistent output dimensions across `settle_output` updates |
| `crates/larp-ultrawide/src/options.rs` | `uw-options.ini` lacked launcher env overrides; >4K DSR could select `3840x2400` | Added `LARP_UW_FOV`, `LARP_UW_HUD_SCALE`, `LARP_UW_BORDERLESS`, `LARP_UW_LOADING_ART` + `cap_auto_res` >4K DSR cap |
| `launcher/src-tauri/src/updater.rs` | Hardcoded `vodka-win64.zip` asset name only and disabled `check_update` / `previous_releases` | Supports `Luffy-Z3-win64.zip`, `Luffy-win64.zip`, `Luffy-v2-win64.zip`, `vodka-win64.zip`, channel failover, and local checksum verification |
| `launcher/src/main.ts` | Hardcoded `"Claude Theft Auto"` hero heading | Replaced with user-configurable `config.theme.heroTitle` |

## Preserved Hardware / Guest Constants

- `crates/larp-hle/src/settings.rs`: `BLOCK_SIZE = 0x6F8` and fixed memory offsets (`0x638`, `0x63C`, `0x640`) match the retail console settings struct layout and must remain fixed.
- `crates/larp-gpu/src/planes.rs`: Rec.709 -> Rec.2020 color primaries and ST.2084 PQ constants match ITU-R BT.2020 / SMPTE ST 2084 standards.
- `crates/larp-ultrawide/src/options.rs`: `hud_scale >= 0.8` lower bound prevents clipped pause-menu labels.
