# `obs-graphics::effect_lookups`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/effect-lookups.c.h` | `obs-graphics::effect_lookups` | No intentional differences. Param index uses `>=` and is null at the count. Annotation index and pass index use `>`, so an index equal to the count is one past the array (characterized, not endorsed). |
