# `obs-scene::item_select`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-item-select.c.h` | `obs-scene::item_select` | Selection preserves NULL, unchanged and detached no-ops, state-before-signal ordering, exact scene/item payloads and synchronous callback reentry. Original-C differential coverage uses complete C-owned items and real signal handlers. Intentional difference: no signal when another thread removed the item since the check (#7738; the C read through its NULL parent). |
