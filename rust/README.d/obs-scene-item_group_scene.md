# `obs-scene::item_group_scene`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-item-group-scene.c.h` | `obs-scene::item_group_scene` | Swapped in hybrid libobs; NULL and non-group items return NULL without reading the source. Groups borrow source context data, including NULL, through private live C field adapters. Callback-only original-C parity checks identity, repeat reads and all item/source/scene bytes. No intentional differences. |
