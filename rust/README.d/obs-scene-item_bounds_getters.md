# `obs-scene::item_bounds_getters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-item-bounds-getters.c.h` | `obs-scene::item_bounds_getters` | Bounds type/alignment/crop getters retain NULL defaults and read only their fields under the captured parent video mutex through the existing C helpers; detached items skip locking. Real-header layout and complete-item differential/mutation tests cover recursive ownership, concurrent blocking/publication and unchanged neighboring float bits. No intended behavior differences. |
