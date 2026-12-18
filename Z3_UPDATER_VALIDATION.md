# LUFFY Z3 — Updater Validation

## Architecture & Security Verification

- **Signed Manifests (`launcher/src-tauri/src/updater/signed.rs`, `scripts/sign-luffy-manifest.mjs`)**:
  - Ed25519 signature verification (`ring::signature::ED25519`) over the manifest payload when `LUFFY_UPDATE_KEY_HEX` is pinned at build time.
  - Enforces `schema_version == 1`, SemVer channel rules (`stable`, `rc`, `dev`), `min_compatible_version`, HTTPS-only asset URLs without embedded credentials, `allowed_release_entry` path sanitization, and per-file size/SHA-256 verification.
- **Incremental Diff & Repair (`signed.rs::attach`, `matches_file`, `updater.rs`, `updater/install.rs`)**:
  - `attach` compares each `ManifestFileEntry` against the local installation (`matches_file`: file type, byte length, and SHA-256) so `asset_size` reflects only missing or changed files.
  - Resumable HTTP range downloads (`resume_offset` validating `206 Partial Content` and `Content-Range` bounds) and atomic staged file replacement (`install::Change` with rollback on failure) preserve user data (`data/`, `cache/`, `D3D12/`, `SDL3.dll`, `launcher-config.json`).
- **Provider Model**:
  - Distinguishes GitHub Releases API (`api.github.com`) and GitHub Releases web (`github.com`) as the same upstream GitHub origin rather than independent mirrors, alongside optional configured HTTPS `ReleaseManifest` providers and local `update-manifest-cache.json` offline fallback.
- **Test Status**:
  - Automated Rust unit tests in `launcher/src-tauri` (`cargo test --manifest-path launcher/src-tauri/Cargo.toml`) and launcher frontend tests (`pnpm.cmd --dir launcher test`) cover channel filtering, manifest validation, rollback pairing, and installation verification. Live remote HTTPS update download against a hosted signed release remains to be tested when a Z3 release is published.
