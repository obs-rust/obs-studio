# `obs-graphics::matrix4`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/matrix4.c` | `obs-graphics::matrix4` | No intentional differences. `matrix4_mul` dots in the SSE `vec4_dot` order. `matrix4_transpose` moves lanes, matching the SSE unpacks bit for bit, so parity is exact (0 ULP) even though the C transpose is SIMD. `|det| < 0.0005` leaves `dst` unchanged. `matrix4_mul_4x3_only` is not exported. Header-inline helpers stay C. |
