# `obs-graphics::active_shader_queries`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/graphics-active-shader-queries.c.h` | `obs-graphics::active_shader_queries` | Swapped in hybrid `libobs` (Refs #5248; prerequisite #5247). Safe Rust checks NULL context before any private field projection, preserves exact debug diagnostics, and forwards the borrowed shader through separate mandatory callbacks with the original device. The existing real device-query adapter archive supports every standalone Rust-static consumer. Tier 1 mirrors the frozen C characterization; Tier 3 compares original-C call/result/diagnostic traces. No intentional differences; Tier 4 is inapplicable. |
