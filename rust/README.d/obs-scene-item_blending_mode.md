# `obs-scene::item_blending_mode`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-item-blending-mode.c.h` | `obs-scene::item_blending_mode` | Swapped in hybrid `libobs`; preserves arbitrary blend enum bits, null diagnostics and atomic transform invalidation through private C adapters. Complete real-item byte parity and enum storage layout checks cover the boundary. No intentional differences. |
