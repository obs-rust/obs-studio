# `obs-graphics::immediate_arguments`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/graphics-immediate-arguments.c.h` | `obs-graphics::immediate_arguments` | Swapped in hybrid `libobs` (group `libobs.ported-graphics-immediate-arguments`). `gs_vertex3f`, `gs_texcoord` and `gs_vertex2v` construct public Vec2/Vec3 values and call the existing vector submission boundary exactly once. Component bits, positive-zero auxiliary/Z lanes, input preservation and full signed texture units match the original extracted C. Context diagnostics, array routing and capacity checks remain downstream. Safe construction tests and GPU-free original-C differential sequences join the existing Graphics category; its real-header vec2/vec3 layout tests cover every field. Unchanged `test_immediate_arguments` and `test_graphics_immediate_render` cover both libraries. No new intentional differences; the existing immediate-unit policy is unchanged. Tier 4 does not apply. |
