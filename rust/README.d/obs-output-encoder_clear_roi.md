# `obs-output::encoder_clear_roi`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-clear-roi.c.h` | `obs-output::encoder_clear_roi` | Clears ROI length under the shared add/enumeration mutex after the original pre-lock empty check; retains allocation and wraps the full-width revision once. The list, its count of changes and the mutex are reached through their owner, `obs-output::ffi::encoder_regions` (#7706). Core state Tier 1 and generated C differential coverage. No behavior change or Tier 4 surface. |
