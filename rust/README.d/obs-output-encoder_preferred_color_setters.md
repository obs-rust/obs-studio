# `obs-output::encoder_preferred_color_setters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-preferred-color-setters.c.h` | `obs-output::encoder_preferred_color_setters` | Preferred color-space and range setters preserve NULL/audio no-ops, current info.type selection, exact enum bits, repeated writes and all unrelated encoder state. Private writable field adapter with Rust-static link support; Tier 1 mirrors unchanged C characterization, with real-header layout and whole-encoder differential coverage. No intentional differences; Tier 4 does not apply. |
