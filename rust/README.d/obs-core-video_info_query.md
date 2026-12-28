# `obs-core::video_info_query`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-video-info-query.c.h` | `obs-core::video_info_query` | Swapped in hybrid libobs (#5179): core, graphics and main-mix gates retain their short-circuit order and leave output untouched on failure; success copies the complete stored struct and borrowed module pointer. Unchanged C characterization, real-header layout and differential parity. No intentional differences; Tier 4 does not apply. |
