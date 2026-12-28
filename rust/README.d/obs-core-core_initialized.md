# `obs-core::core_initialized`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-core-initialized.c.h` | `obs-core::core_initialized` | Swapped in hybrid `libobs` (group `libobs.ported-core-initialized`). Public `obs_initialized` compares the core pointer with null without dereferencing it, including before startup and after shutdown. A private adapter exposes only the global pointer slot. Tier 1 mirrors the lifecycle characterization; Tier 2 runs unchanged `test_core_initialized` and core-info characterization against both libraries; Tier 3 compares the original C query and production adapter over null and randomized pointer values, with real-header scalar layout checks. No public struct is mirrored; Tier 4 does not apply. |
