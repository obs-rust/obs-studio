# `obs-graphics::linear_srgb`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/graphics-linear-srgb.c.h` | `obs-graphics::linear_srgb` | Swapped in hybrid `libobs` (group `libobs.ported-graphics-linear-srgb`). `gs_get_linear_srgb()` reads the current context flag or returns false without a context, preserving its exact debug log through `graphics-linear-srgb-fields.c.h`. The private field-pointer adapter also supplies standalone Rust-static consumers; Rust mirrors no private layout and does not call `blog`. The unchanged actual-library `test_graphics_linear_srgb` covers both values, absent context, exact logging, repeated reads and no mutation. Tier 1 uses the existing Graphics category binary; Tier 3 compiles the extracted getter and field adapter with the real private header, checks bool size/alignment and the field offset, and compares randomized reads, state and logs with persistence disabled. No intentional behavior differences; Tier 4 does not apply. |
