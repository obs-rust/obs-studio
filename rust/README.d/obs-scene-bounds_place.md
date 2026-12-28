# `obs-scene::bounds_place`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-bounds-place.c.h` | `obs-scene::bounds_place` | Swapped in hybrid `libobs` (group `libobs.ported-scene-bounds-place`). `obs_bounds_place` and `add_alignment` remain internal and hidden. Absolute/relative bounds resolution stays in the scene. Preserves alignment precedence, integer division, strict crop threshold, half-away rounding, crop sentinels and flip adjustments. The unchanged cmocka source also links directly against the Rust archive to exercise these private symbols. No differences for C-defined conversions; Rust saturates float-to-integer conversions where C is undefined. |
