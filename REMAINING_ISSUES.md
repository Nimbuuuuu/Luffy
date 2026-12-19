# Remaining Issues (Luffy Z3.1)

1. **Live Gameplay Verification Required:**
   - Live in-game captures (stationary vs. moving camera/vehicles/NPCs/foliage, 640x360 through 3840x2160, cold vs. warm pipeline caches, and Series S/X reference comparison) have not been executed in this session.
   - The 30 FPS world target (accuracy profile without DLSS/FG) and intermittent white pixelated screen reproduction remain unverified in live gameplay.
2. **Wide-Tile `y >= 256` Capacity (`crates/larp-shader/src/wide_tiles.rs`):**
   - `wide_tiles::word` encodes 9-bit `x` (`0..=511`) and 8-bit `y` (`0..=255`). Resolutions requiring `y >= 256` at 8px tile height (above 2048 px height if using 8px tiles) cannot fit in 8 bits without changing the packed 32-bit tile word format.
3. **GitLab `main` Protected Branch:**
   - `origin` (GitHub) and GTAHub `main` + `devlopment` were updated at `v3.0.0`, while GitLab `main` rejected push due to GitLab branch protection on the initial commit.
