# `obs-output::encoder_preferred_color_setters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-preferred-color-setters.c.h` | `obs-output::encoder_preferred_color_setters` | Preferred color-space and range setters preserve NULL/audio no-ops, current info.type selection, exact enum bits, repeated writes and all unrelated encoder state. The fields go through their owner, `obs-core::ffi::encoder_video_request` (#7706); Tier 1 mirrors unchanged C characterization, with whole-encoder differential coverage. No intentional differences; Tier 4 does not apply. |
