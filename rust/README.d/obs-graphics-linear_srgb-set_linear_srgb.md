# `obs-graphics::linear_srgb::set_linear_srgb`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/graphics-set-linear-srgb.c.h` | `obs-graphics::linear_srgb::set_linear_srgb` | Swapped in hybrid `libobs` (group `libobs.ported-graphics-set-linear-srgb`). `gs_set_linear_srgb()` returns the previous context flag and stores the new flag; without a context it returns false and preserves the exact debug log. Reuses the getter's real-header field adapter and native link support; no private layout mirror. The unchanged C setter characterization, safe-core tests, exhaustive and randomized stateful C-oracle parity cover writes, repeated writes, reads, missing context, state and logging. No intentional differences; Tier 4 does not apply. |
