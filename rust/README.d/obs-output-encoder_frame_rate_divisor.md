# `obs-output::encoder_frame_rate_divisor`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-frame-rate-divisor.c.h` (extracted from `obs-encoder.c.h`) | `obs-output::encoder_frame_rate_divisor` | Public frame-rate-divisor getter. Preserves NULL and audio-type defaults, historical setter diagnostics, current-info type selection, full-width divisor and no mutation. The frame rate divisor goes through its owner, `obs-core::ffi::encoder_timebase` (#7706). Borrowed private fields; real-header layout and callback-based randomized Tier 3 parity; unchanged actual-library Tier 2 on both libraries. No intended differences; Tier 4 inapplicable. |
