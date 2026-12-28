# `obs-scene::item_transform_getters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-item-transform-fields.c.h` | `obs-scene::item_transform_getters` | Rotation and alignment getters retain NULL defaults and read only their fields under the captured parent video mutex through the existing C item-fields lock adapters. No Rust-side lock. Tier 1 mirrors the actual-library characterization, real-header prefix layout is checked, and callback-only Tier 3 compares complete item bytes, bit-exact float edges and arbitrary bits, recursive/detached/NULL paths and concurrent publication. No intentional differences. |
