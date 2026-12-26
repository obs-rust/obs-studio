# `obs-graphics::quat`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/quat.c` | `obs-graphics::quat` | No intentional differences. `quat_dot` sums in the SSE order. `quat_get_dir` computes the Z axis of `matrix3_from_quat` (that file stays C). `quat_from_matrix3` reads the `matrix3` as a `matrix4`, including each axis `w` lane, as the C cast does. Header-inline helpers stay C. |
