# LUFFY Z3 — Updater Architecture

## Design (`launcher/src-tauri/src/updater.rs`, `updater/history.rs`, `updater/install.rs`)

- **Release Channels**: `Stable` (`ReleaseChannel::Stable`, non-prerelease SemVer tags), `Release Candidate` (`Rc`, includes `-rc` prereleases), and `Development` (`Dev`, includes preview builds).
- **Redundant HTTPS Providers & Failover**:
  - `check_with_channel` tries configured custom HTTPS `ReleaseManifest` URL (if set), official GitHub Releases API (`https://api.github.com/repos/Nimbuuuuu/Luffy/releases`), and GitHub Releases web mirror (`https://github.com/Nimbuuuuu/Luffy/releases`) with bounded exponential backoff (`0 ms`, `250 ms`, `500 ms`).
  - Falls back cleanly to `update-manifest-cache.json` (`Offline Cache`) when offline.
- **Asset & Executable Compatibility**:
  - Supports `Luffy-Z3-win64.zip`, `Luffy-win64.zip`, `Luffy-v2-win64.zip`, and legacy `vodka-win64.zip` archives.
  - `install::unpack` accepts `Luffy.exe`, `Luffy.Dev.exe`, `Luffy.Launcher.exe`, `luffy-validator.exe`, `luffy-gpu-check.exe`, `shader-replace/`, and legacy `vodka*.exe` entries.
- **Integrity Verification**:
  - `verify_installation` checks installed files against `update-manifest-cache.json` or `CHECKSUMS.sha256` (falling back to core binary presence) and surfaces missing/mismatched counts in `Settings -> Game & Paths`.
- **Preserved User Data**: Never overwrites `data/`, `cache/`, `D3D12/`, `SDL3.dll`, `launcher-config.json`, or game assets.
