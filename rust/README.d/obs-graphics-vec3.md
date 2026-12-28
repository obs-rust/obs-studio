# `obs-graphics::vec3`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/vec3.c` | `obs-graphics::vec3` | No intentional differences. `Vec3` keeps the SSE `w` lane because `vec3_dot` multiplies it. `vec3_rand` calls `rand_float` from the math-extra port. Header-inline helpers stay C. |
