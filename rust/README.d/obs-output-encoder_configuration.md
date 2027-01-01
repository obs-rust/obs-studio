# `obs-output::encoder_configuration`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-configuration.c.h` | `obs-output::encoder_configuration` | Public scaled-size, GPU-scale-type and frame-rate-divisor setters. Preserves ordered validation, warnings, field updates and override lifecycle. The scaled size and the scale type go through their owner, `obs-core::ffi::encoder_video_request` (#7706). The frame rate divisor goes through its owner, `obs-core::ffi::encoder_timebase` (#7706). Private C layout adapters, safe orchestration, unchanged direct C coverage and original-C state/log/effect differential checks. No intended behavior changes; Tier 4 inapplicable. |
