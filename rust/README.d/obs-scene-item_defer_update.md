# `obs-scene::item_defer_update`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-sceneitem-defer-update.c.h` | `obs-scene::item_defer_update` | Atomic begin/end retain the C-owned long counter and native ordering. Only an end whose decrement returns zero calls the existing bounds-transform adapter; begin reaching zero and negative counts remain quiet. Exact NULL diagnostics are preserved. Unchanged actual-library Tier 2 and per-operation C differential traces cover the swap. No intentional differences. |
