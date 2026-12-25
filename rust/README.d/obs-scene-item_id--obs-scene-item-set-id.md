# `obs-scene::item_id`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-item-set-id.c.h` | `obs-scene::item_id` | Exact signed ID store through the existing real-header-verified prefix, preserving all other item bytes and the non-null precondition. Unchanged scene_item_save_and_add characterization and whole-item differential parity; no intentional differences or new private adapter. |
