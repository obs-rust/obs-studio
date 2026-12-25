# `obs-graphics::vec2`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/vec2.c` | `obs-graphics::vec2` | `vec2_norm` leaves dst unchanged for zero/NaN length, as in C; header-inline helpers stay C |
