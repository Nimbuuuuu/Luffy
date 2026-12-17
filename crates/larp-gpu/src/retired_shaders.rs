/// Replacements that shipped broken and are no longer shipped. A launcher
/// update only adds and overwrites files, so their `.dxil` can still be in
/// an installed folder; skipping them by name keeps the translation in use.
/// Take a name out of this list when a fixed replacement comes back.
const RETIRED: &[&str] = &[
    // Issue #16: vertex explosions on palms, plants and ground cover (v0.4.6–v0.4.8).
    "adc5c689b0552cc2.mesh",
    "89a622617919c92a.mesh",
    "a6a6702e5c2a8ba9.mesh",
    "b7a81f5b96f4ca93.mesh",
    // Issue #109 / #123 / #31 / #63 / #80: orphaned foliage pixel replacements (paired with the
    // retired mesh shaders above) plus hand-written graphics-stage replacements whose constant-row
    // user-data cbuffer reads bypass the #2811 NVIDIA USER_ZERO fix (black objects, red foliage
    // flicker, and tree model swapping on NVIDIA).
    "64ea0f3428db6a24.pixel",
    "6539386abadf88c7.pixel",
    "43e24028d4a1faef.pixel",
    "43fc2af1f70920f1.pixel",
    "456f02b52910aabc.pixel",
    "2d0cace65bc05bb2.pixel",
    "e732a8b4bea4c0dd.vertex",
    "1d7b30217b395cd8.vertex",
    "23f70fe3863757dc.vertex",
    "25ebc92075b62822.vertex",
    "72c739b61097456d.vertex",
    "f841ad74ec6e7367.mesh",
    "5bd95fdec765c0d6.mesh",
    // #663, #675: the 0.6.0 local light march leaves bright blocks in nightclub fog.
    "6697dff15287e544.compute",
];

/// Experimental hand-written compute rewrites disabled by default (`LARP_HAND_SHADER_REWRITES=1`
/// opts back in) so native console translations run with Wave32/SSR/first-lane fixes instead of
/// `[WaveSize(32)]` GI/material-mask approximations.
const EXPERIMENTAL_REWRITES: &[&str] = &[
    "34fb51b8a0312e82.compute",
    "f0c91b4d2578f5bf.compute",
    "2dc364df5d3278b8.compute",
    "940c2635dc1312f4.compute",
    "1aa247ed3653b616.compute",
];
