# `obs-core::canvas_video_getter`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-canvas-video-getter.c.h` | `obs-core::canvas_video_getter` | Swapped in hybrid libobs (#3945): returns the borrowed mix video pointer or NULL without locks, references or mutation. C owns both layouts through private field addresses. Tier 1 mirrors unchanged actual-library characterization; Tier 3 checks real-header field-view layout and exact pointer/state parity. No exclusions or intentional differences. |
