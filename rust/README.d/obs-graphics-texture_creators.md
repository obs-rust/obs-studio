# `obs-graphics::texture_creators`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/texture-creators.c.h` | `obs-graphics::texture_creators` | Swapped in hybrid libobs. The safe core validates context presence, orders mip warnings before backend dispatch, and suppresses initial data only for cube render targets whose mipmaps were disabled. Thin Rust ABI exports preserve both creator signatures; a C adapter accesses the private device table. Tier 1 mirrors the unchanged C characterization; Tier 3 compares exact logs, arguments and results against the original C, including missing contexts and backend failures. No intentional differences; Tier 4 does not apply. |
