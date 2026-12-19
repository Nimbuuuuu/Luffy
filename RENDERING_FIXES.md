# Rendering Fixes (Luffy Z3.1)

1. **Shadow Classifier Env Parsing (`crates/larp-shader/src/emit/by_hash.rs`):**
   - Added `parse_classifier_uint_env(raw: Option<&str>) -> Option<bool>`:
     - `"1" | "on" | "true"` (case-insensitive) -> `Some(true)`
     - `"0" | "off" | "false"` (case-insensitive) -> `Some(false)`
     - `None`, `""`, `"default"`, `"auto"`, or unrecognized values -> `None`, falling back to `super::host_is_amd()` (`false` on NVIDIA RTX).
2. **Wide-Tile Coverage & Boundary Verification (`crates/larp-shader/src/wide_tiles.rs`):**
   - Preserved `LARP_WIDE_TILES` default (`true`) and added synthetic tests covering fully lit (`0x0001`), fully shadowed (`0x0003`), partial coverage (`0x2005`, `0x4001`), tile borders, `x=256` boundary crossing, and `y=255` bounds.
3. **11-Stage Rendering Correctness Contract (`crates/larp-gpu/src/validator.rs`):**
   - Added `ContractStage` (11 stages from `GuestRequest` to `FinalPresentation`), `ContractStatus` (`Requested`, `Pending`, `Ready`, `Recorded`, `Submitted`, `Completed`, `Consumed`, `Failed`, `Unknown`), `VerificationState` (`Confirmed`, `Failed`, `Unknown`), `RenderContractTrace`, and `emit_contract_trace` (zero overhead when `LARP_VALIDATOR_LOG` is unset).
4. **Previously Landed Z3 Fixes Preserved on `devlopment`:**
   - `crates/larp-gpu/src/rt.rs`: `resolve_scratch_allocation` fallback on downgraded AS updates, `update_compatible` / `geom_signature` prebuild checks, mixed-batch ordering, and `RtDiagnosticsSnapshot`.
   - `crates/larp-gpu/src/dlss.rs`, `fsr.rs`, `xess.rs`: Consecutive-dispatch `reset_history`, DLSS-only `negate_jitter`, and `SIZES` teardown reset.
