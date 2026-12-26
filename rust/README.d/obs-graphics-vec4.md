# `obs-graphics::vec4`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/vec4.c` | `obs-graphics::vec4` | No intentional differences. `Vec4::dot` sums in the SSE `vec4_dot` order. Header-inline helpers stay C. |
