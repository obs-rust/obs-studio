# `obs-graphics::shader_param_introspection`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/shader-param-introspection.c.h` | `obs-graphics::shader_param_introspection` | Hybrid replacement for the four shader parameter introspection dispatchers (#4621). Context and pointer validation order, exact diagnostics and defaults, opaque pointers, backend results and partial info writes are preserved. Real private callback adapters, shared public info layout, unchanged C characterization and original-C differential tests cover the swap. No intentional differences. |
