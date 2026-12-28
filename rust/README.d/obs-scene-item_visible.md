# `obs-scene::item_visible`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-item-visible.c.h` | `obs-scene::item_visible` | Swapped in hybrid `libobs`; NULL returns false and live items retain the atomic `user_visible` load through a private C adapter. Exact callback-only Tier 3 parity covers every characterized flag combination and reloads after an atomic store. |
