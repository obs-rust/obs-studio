# `obs-graphics::bounds`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/bounds.c` | `obs-graphics::bounds` | `bounds_under_plane` and `bounds_plane_test` set the corner `w` lanes to 0. C leaves them uninitialized, and `vec3_dot` reads them, so those two are not compared to the oracle. The safe `plane_test` returns `BOUNDS_OUTSIDE` (1), `BOUNDS_INSIDE` (2), or `BOUNDS_PARTIAL` (3); the C `bool` return collapses every one of those to 1, and the shim does too. `bounds_intersects_obb` uses a zero matrix when `|det| < 0.0005`; C leaves that inverse uninitialized, and parity skips those matrices. `vec3_min` / `vec3_max` follow SSE (the second lane unless the comparison holds). A ray or line miss does not write `*t`. Index 8 of `bounds_get_point` writes a corner; `i > 8` writes nothing. Header-inline helpers stay C. |
