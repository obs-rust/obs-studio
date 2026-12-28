# `obs-core::canvas_channel_getter`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-canvas-channel-getter.c.h` | `obs-core::canvas_channel_getter` | Swapped in hybrid libobs (#3952): delegates to the embedded view, preserving bounds, channel mutex and new-reference ownership. C owns layout and the unchanged view operation. Tier 1, real-header layout, callback-only Tier 3 and unchanged actual-library Tier 2 characterize retained, empty and expired channels. NULL canvas is original C UB and excluded; no intentional differences. |
