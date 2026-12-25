# `obs-scene::coords`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-coords.c.h` | `obs-scene::coords` | Swapped in hybrid `libobs` (group `libobs.ported-scene-coords`). `obs-scene.c` calls the nine functions inside libobs. The C file has no `EXPORT`, so the shims stay hidden. The scene still reads the canvas and still decides nudge and keep-scale; those wrappers stay in `obs-scene.c.h`. `floorf` is `Vec2::floor`. Kept, characterized, not endorsed: positive half-pixel ties go up and negative ties go toward zero, and the way back does not nudge. `test_scene_coords` compiles the C into itself, so only Tier 3 compares the swap. No intentional differences. |
