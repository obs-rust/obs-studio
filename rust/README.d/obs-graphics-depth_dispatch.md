# `obs-graphics::depth_dispatch`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/state-depth-entrypoints.c.h` | `obs-graphics::depth_dispatch` | Rust depth enable/function dispatch preserves missing-context diagnostics, exact bool/enum forwarding, repeated calls and device identity. Safe Tier 1 mirrors `test_depth_dispatch`; original-C Tier 3 recording-backend sequences and unchanged Tier 2 characterize the ABI. No intentional differences; Tier 4 is inapplicable. |
