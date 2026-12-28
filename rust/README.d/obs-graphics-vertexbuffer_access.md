# `obs-graphics::vertexbuffer_access`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/vertexbuffer-access.c.h` | `obs-graphics::vertexbuffer_access` | `gs_vertexbuffer_flush` and `gs_vertexbuffer_get_data`: context-first validation, exact diagnostics, exactly-once dispatch and opaque result identity, including NULL. Private layout and variadic logging stay in the real C adapter. No intentional differences. Tier 3 compares real extracted C wrappers in the Graphics category; unchanged `test_graphics_immediate_render` covers the public wrappers. |
