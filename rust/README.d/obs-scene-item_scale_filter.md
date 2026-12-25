# `obs-scene::item_scale_filter`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-item-scale-filter-setter.c.h` | `obs-scene::item_scale_filter` | Swapped in hybrid `libobs`. Preserves NULL pointer diagnostics, every stored enum bit and sequentially consistent atomic transform invalidation, including repeated filters. Reuses the render-prefix real-header layout test; complete-item differential parity covers enum edges, random values and NULL. Existing `test_scene_rotated_scale_filter` remains unchanged. No intended differences. |
