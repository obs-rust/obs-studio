# `obs-graphics::shader_params`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/graphics-shader-params.c.h` | `obs-graphics::shader_params` | Eight scalar/matrix/vector shader writes (#4424). Safe Rust validates context, parameter and value in the original order and dispatches once. Thin opaque C backend adapters preserve scalar bits and pointer identity without mirroring private layouts. The unchanged `test_graphics_shader_params` checks both libraries; Tier 3 uses the original extracted C with a thread-local recording backend, including exact diagnostics. No intentional differences. |
