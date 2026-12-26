# `obs-graphics::math_extra`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/math-extra.c` | `obs-graphics::math_extra` | `polar_to_cart` and `cart_to_polar` set `w` to 0. C leaves that lane uninitialized except when `cart_to_polar` zeros a length within `EPSILON`, so parity compares xyz only. `polar_to_norm` does not write `w`. `vec3_close` is one-sided, so `calc_torque` copies `v2` when every lane of `v1 - v2` is `< EPSILON`. `dst == v1` uses the `v1` read before the store. `rand_float` calls the C library `rand` / `RAND_MAX`. Header-inline `get_percentage` and `get_percentagei` stay C. |
