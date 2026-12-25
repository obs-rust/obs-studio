# `obs-scene::item_info_getters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-item-info-getters.c.h` | `obs-scene::item_info_getters` | Synchronized `obs_sceneitem_get_pos()`, `obs_sceneitem_get_bounds()` and `obs_sceneitem_get_info2()`. A NULL item leaves output untouched, including a NULL output; a NULL info writes nothing and takes no lock. Absolute values keep every float bit. Relative position, scale and bounds keep the existing C canvas conversions (`obs_sceneitem_pos_canvas_read`, `obs_sceneitem_scale_canvas_read`, `obs_sceneitem_size_canvas_read` in `obs-scene.c.h`), in the C order, under the captured parent's video mutex, with no Rust lock. The info is written field by field, so its padding keeps the caller's bytes; outputs may alias the stored field. Actual-library C characterization (`test_scene_item_info_getters`), real-header layout, callback-only differential and concurrent publication tests cover the seam. No intended differences. |
