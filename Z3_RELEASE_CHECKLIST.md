# LUFFY Z3 — Release Checklist

- [x] Working branch is `devlopment` (not merged to `main` prematurely).
- [x] Shader translation defaults to precise IEEE math (`3c59749`) and `LARP_WIDE_TILES` is keyed in `SWITCHES`.
- [x] `dxgi::default_profile_size` honors Series S (`1920x1080`) vs Series X (`3840x2160`) when `LARP_RESOLUTION` is unset.
- [x] Post-display color calibration (`planes.rs` + `host.rs` + WaveLauncher Calibration UI) bypasses cleanly at neutral defaults.
- [x] 8 Graphics Profiles + Custom Profile Save/Duplicate/Export/Import implemented and persisted.
- [x] Multi-channel updater (`Stable` / `RC` / `Dev`), custom HTTPS provider failover, `Luffy-*.zip` unpacking, and `verify_installation` implemented.
- [x] `larp-shader`, `larp-gpu`, `larp-launcher` unit tests, `tsc --noEmit`, `vite build`, and 12-locale checks all pass.
- [ ] Run final full workspace `scripts\package-luffy.ps1 -Validate` + `luffy-gpu-check.exe`, compress `dist\Luffy-Z3-win64.zip`, and push `devlopment`.
