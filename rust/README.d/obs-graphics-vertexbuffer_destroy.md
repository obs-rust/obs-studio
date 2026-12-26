# `obs-graphics::vertexbuffer_destroy`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/vertexbuffer-destroy.c.h` | `obs-graphics::vertexbuffer_destroy` | Context validation precedes the null-buffer no-op; a live buffer dispatches exactly once to the current device with the unchanged opaque pointer. Exact original-C oracle trace and unchanged immediate-render C coverage. No intentional differences. |
