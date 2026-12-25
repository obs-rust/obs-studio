# `obs-scene::item_crop_getter`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-item-crop-fields.c.h` | `obs-scene::item_crop_getter` | The crop getter preserves item-before-output debug diagnostics, all four signed integers and the captured parent video mutex. Complete output/state byte parity, real-header layout, integer extremes, recursive ownership and concurrent publication are covered. No intentional differences. |
