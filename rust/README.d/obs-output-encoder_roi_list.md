# `obs-output::encoder_roi_list`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-roi-list.c.h` | `obs-output::encoder_roi_list` | Swapped in hybrid libobs. Safe admission, append/increment and reverse enumeration reuse the ROI arithmetic helpers, reaching the C-stored list and its mutex through their owner, `obs-output::ffi::encoder_regions` (#7706), and the scaled size through `obs-core::ffi::encoder_video_request`. Unscaled callbacks mutate stored entries; scaled callbacks receive temporary copies. The original C remains in the legacy oracle and C reference. Tier 1 mirrors all 12 unchanged C characterization cases; Tier 3 checks randomized lists, callback mutation, lock ordering, dimensions, counters and exact null diagnostics. No behavior or protocol change. The encoder's media goes through its owner, `obs-core::ffi::encoder_media` (#7706). |
