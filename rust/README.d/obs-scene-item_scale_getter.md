# `obs-scene::item_scale_getter`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-item-scale-fields.c.h` | `obs-scene::item_scale_getter` | Synchronized vec2 scale getter preserves NULL output storage and exact stored float bits. Relative coordinates retain the existing C canvas conversion under the captured parent video mutex, with no Rust lock. Actual-library C characterization, real-header layout, callback-only differential/mutation and concurrent publication tests cover the seam. No intended differences. |
