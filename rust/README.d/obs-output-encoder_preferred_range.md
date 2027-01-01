# `obs-output::encoder_preferred_range`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-preferred-range.c.h` | `obs-output::encoder_preferred_range` | Stored video range getter through its owner, `obs-core::ffi::encoder_video_request` (#7706). Preserves NULL/audio defaults and all video range bits with unchanged encoder state; C characterization and exact differential tests cover the swap. No intentional differences. |
