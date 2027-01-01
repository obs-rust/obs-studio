# `obs-output::encoder_preferred_format`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-preferred-format.c.h` | `obs-output::encoder_preferred_format` | Public preferred-video-format getter. Preserves stored video format bits, NULL/audio defaults and unchanged encoder state. The field goes through its owner, `obs-core::ffi::encoder_video_request` (#7706); Tier 1 mirrors existing characterization, with exact differential coverage. |
