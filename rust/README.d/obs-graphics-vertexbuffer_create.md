# `obs-graphics::vertexbuffer_create`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/vertexbuffer-create.c.h` | `obs-graphics::vertexbuffer_create` | Safe Rust copies each optional vertex array (including vec3 padding) and each texture-coordinate array with original width/count, preserving pass-through and ownership on backend failure. Context validation and dispatch use a private C seam. Tier 1 mirrors `test_vertexbuffer_create`; Tier 3 compares original C, measured public layouts, pointer independence and exact logs. No intentional differences; Tier 4 does not apply. |
