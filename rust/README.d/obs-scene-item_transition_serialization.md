# `obs-scene::item_transition_serialization`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-item-transition-serialization.c.h` | `obs-scene::item_transition_serialization` | Swapped in hybrid `libobs`; safe save/load orchestration preserves identity keys, settings ownership, show/hide isolation and truncating duration conversion. Registered-transition C characterization covers creation, replacement and clear lifetimes. One intentional difference (#7783): the save runs under the parent's video lock, which the setter swaps the slot under; the original takes no lock, so a caller without the scene's lock (the frontend) could see the transition freed. |
