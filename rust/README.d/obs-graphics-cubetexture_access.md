# `obs-graphics::cubetexture_access`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/texture-cube-access.c.h` | `obs-graphics::cubetexture_access` | No intentional differences. Safe Rust preserves context-before-NULL diagnostics, silent destroy(NULL) with context, getter defaults, opaque pointer forwarding and exactly-once backend dispatch. Only the backend releases the texture. Real-header adapter, unchanged C characterization and randomized original-C differential tests cover the swap; Tier 4 is inapplicable. |
