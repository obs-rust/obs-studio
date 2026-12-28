# `obs-scene::item_locked_setter`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-item-locked-setter.c.h` | `obs-scene::item_locked_setter` | Lock changes retain NULL, unchanged and detached false returns. The existing real-header-tested item prefix writes only locked before the real C signal adapter emits item, locked and scene. Direct C characterization and sequence differential tests preserve signal count/payload and every neighboring byte. No intended differences. |
