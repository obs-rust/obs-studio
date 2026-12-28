# `obs-graphics::effect_file`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/graphics_effect_file.c.h` | `obs-graphics::effect_file` | Effect-file cache lookup and creation (#4308): context-first validation, first exact byte path match, UTF-8/BOM reader, original constructor/error storage, and read-buffer release on success or failure. Private C collaborators preserve layout, allocator and diagnostic formats. Tier 1 `shader::effect_file`, Tier 3 `shader::effect_file_parity`, direct C characterization `test_effect_file`, and unchanged real-device Tier 2 `test_effect_destroy`; no intentional differences. |
