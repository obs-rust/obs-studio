# `obs-graphics::resource_destroy`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/graphics-resource-destroy.c.h` | `obs-graphics::resource_destroy` | The five destroy entry points: context validation, the silent null no-op, the source profiler's GPU memory removal before the device call for textures, volume textures, stage surfaces and z-stencils, and none for a swap chain. Thin Rust ABI exports and a private C adapter keep the context layout, memory table and device exports in C. Tier 1 covers the order; Tier 3 compiles the unchanged originals against renamed shadow exports and compares them with the Rust shims over matching recording fixtures. No intentional differences. |
