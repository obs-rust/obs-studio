# `obs-graphics::immediate_scalars`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/graphics-immediate-scalars.c.h` | `obs-graphics::immediate_scalars` | Swapped in hybrid `libobs` (group `libobs.ported-graphics-immediate-scalars`). `gs_vertex2f` and `gs_normal3f` construct the public `vec3` with positive-zero auxiliary lane, then call the unchanged C vector submission functions; context validation, capacity checks and rendering remain at that boundary. Safe-core edge tests and original-C oracle parity compare exact component bits (including signed zeros and nonfinite inputs) and randomized callback sequences in the existing Graphics category. The existing vec3 layout test checks every field against the real C header. Unchanged `test_graphics_immediate_render` covers the swap's lifecycle paths. No intentional differences; Tier 4 does not apply. |
