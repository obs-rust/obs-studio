# `obs-scene::blend`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-blend.c.h` | `obs-scene::blend` | Swapped in hybrid `libobs`. The file is one table, so the shim is the table: `obs_blend_mode_params`, a `#[no_mangle]` static built at compile time from the safe core, with the row struct `struct obs_blend_mode_param` from the private `libobs/obs-scene-blend.h`. The table now has external linkage in C as well (it was `static`), so `obs-scene.c` reads it from another translation unit; the symbol is hidden in both libobs builds. `render_item_texture()` still indexes it unchecked: a mode past `OBS_BLEND_DARKEN` reads past the end in both. No intentional differences. |
