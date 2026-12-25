# `obs-output::encoder_scaling_enabled`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-scaling-enabled.c.h` | `obs-output::encoder_scaling_enabled` | Public scaling-enabled getter swapped in hybrid libobs. NULL returns false with the original debug diagnostic; either nonzero scaled axis enables scaling regardless of encoder type. Borrowed field addresses avoid mirroring the private layout. Actual-library C characterization, real-header layout and exact differential coverage preserve behavior and unchanged state. No intentional differences. |
