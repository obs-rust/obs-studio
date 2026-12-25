# `obs-scene::bounds`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-bounds.c.h` | `obs-scene::bounds` | Swapped in hybrid `libobs`. `obs-scene.c` calls `obs_bounds_fit_scale` inside libobs. The C file has no `EXPORT`, so the shim stays hidden. None and any other type leave the scale unchanged. A zero size on the axis a fit divides by leaves the scale unchanged. `vec2_mulf` stays the header inline. No intentional differences. |
