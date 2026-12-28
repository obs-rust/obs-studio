# `obs-graphics::texture_render`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/texture-render.c.h` | `obs-graphics::texture_render` | No intentional differences. The safe core drives the graphics calls through a `Device` trait in the C order; the shim implements it with the public `gs_*` functions (texture creation is Rust; other device calls remain C). Cargo tests use the oracle crate's recording device. The texrender is a `bmalloc` block, so `bnum_allocs` counts it as before. Characterized, not endorsed: a failed texture create keeps the new size, so the same size does not retry; a second begin before end saves the texrender's own target; end without begin restores the zeroed previous state and marks it rendered. `gs_texrender_get_format(NULL)` is not checked, as in the C. |
