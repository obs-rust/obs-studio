# `obs-graphics::matrix3`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/matrix3.c` | `obs-graphics::matrix3` | No intentional differences. `matrix3_inv` reimplements the `matrix4_inv` cofactor path (including the `0.0005` determinant cutoff and the "write nothing, then clear `t.w`" failure). The transpose copies `z.w` into every axis `w` lane, as the SSE shuffles do. Header-inline helpers stay C. |
