# `obs-graphics::plane`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/plane.c` | `obs-graphics::plane` | No intentional differences. `vec3_cross` and `vec3_norm` follow the header SSE, including a zero normal when the length squared is not positive. `plane_transform` moves the normal as a point. `plane_intersection_line` does not write `*t` on a miss. Header-inline helpers stay C. |
