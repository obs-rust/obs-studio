# `obs-output::encoder_preferred_color_space`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-preferred-color-space.c.h` | `obs-output::encoder_preferred_color_space` | Stored video color space getter through its owner, `obs-core::ffi::encoder_video_request` (#7706). Preserves NULL/audio defaults, all stored video color space bits and unchanged encoder state. C characterization and exact differential coverage; no intentional differences. |
