# `obs-scene::item_crop_setter`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-item-crop-setter.c.h` | `obs-scene::item_crop_setter` | Swapped in hybrid `libobs` (group `libobs.ported-scene-item-crop-setter`). Public `obs_sceneitem_set_crop` reuses the crop getter's layout-checked item prefix and the existing item fields lock, so it needs no new C adapter. It clamps the input before the lock, compares the raw input (not the clamped crop) with the stored one under the lock, stores the clamped crop and sets `update_transform` after the unlock; a negative input therefore stores and marks every time (characterized, not endorsed). Null item and crop keep their debug diagnostics, item first. The unchanged C characterization runs against hybrid and C reference; Tier 3 compares whole-item bytes, the lock release and lock waiting against the verbatim C with the original clamp. No intentional differences. |
