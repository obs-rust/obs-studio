# `obs-graphics::device_load`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/graphics-device-load.c.h` | `obs-graphics::device_load` | Swapped in hybrid `libobs` (#5032; prerequisite #5023, Refs #5018). The five `gs_load_*` buffer, texture and sampler entry points check the context in safe Rust, preserve exact original-function debug diagnostics, and forward device identity, nullable handles (NULL unbinds), signed units and both default-sampler 3D values unchanged through private C field adapters. The original C remains in its own reference-only ported group and a verbatim legacy oracle copy. Tier 1 mirrors every assertion of unchanged `test_graphics_device_load`; Tier 3 compares the Rust ABI with original C on boundary matrices and random sequences in the existing Graphics category binary. No intentional differences; Tier 4 does not apply. |
