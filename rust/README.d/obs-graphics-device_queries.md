# `obs-graphics::device_queries`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/graphics-device-queries.c.h` | `obs-graphics::device_queries` | Swapped in hybrid `libobs` (Refs #5070; prerequisite #5068). Safe Rust checks context before private C field/dispatch adapters, distinguishes missing context from backend -1/zero, and preserves the optional adapter-count callback fallback and exact diagnostics. Original bodies remain reference-only and in a verbatim legacy oracle. Tier 1 mirrors unchanged `test_graphics_device_queries`; Tier 3 compares signed/unsigned boundaries and bounded random queries through the real adapters in the existing graphics binary. |
