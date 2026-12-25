# `obs-core::get_video`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-get-video.c.h` | `obs-core::get_video` | Borrowed main-canvas video output (#5354). The private adapters read the current main-canvas field, its mix and the mix's video, one borrowed read each; safe Rust answers NULL for no main canvas, no mix (before the first video reset) or no video, else the video by identity, with no reference, lock or write. Tier 1 mirrors unchanged `test_get_video` plus the NULL main canvas that test cannot reach; original-C Tier 3 checks every canvas/mix/video state switched between reads, unchanged fixture bytes and the real adapter layout. Unchanged Tier 2 runs both actual libraries. Initialized core, live canvas and mix required; no intentional differences. |
