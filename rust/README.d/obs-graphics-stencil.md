# `obs-graphics::stencil`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/stencil-state-entrypoints.c.h` | `obs-graphics::stencil` | Stencil test/write, comparison and operation dispatch through the current device. The safe core suppresses absent-context callbacks and preserves repeated calls and fail/zfail/zpass order. C adapters retain private layout, callback signatures and exact LOG_DEBUG diagnostics. Original C remains in the reference group and oracle. Unchanged public-API recording-device characterization, exhaustive safe-core tests and randomized differential sequences cover all three sides, eight comparisons, six operations and undeclared enum values, device identity and missing context. No intentional behavior changes; Tier 4 does not apply. |
