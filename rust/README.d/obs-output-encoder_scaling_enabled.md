# `obs-output::encoder_scaling_enabled`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-scaling-enabled.c.h` | `obs-output::encoder_scaling_enabled` | Public scaling-enabled getter swapped in hybrid libobs. NULL returns false with the original debug diagnostic; either nonzero scaled axis enables scaling regardless of encoder type. The scaled size goes through its owner, `obs-core::ffi::encoder_video_request` (#7706). Actual-library C characterization and exact differential coverage preserve behavior and unchanged state. No intentional differences. |
