# `obs-output::encoder_preferred_range`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-preferred-range.c.h` | `obs-output::encoder_preferred_range` | Stored video range getter through borrowed real-header field addresses. Preserves NULL/audio defaults and all video range bits with unchanged encoder state; C characterization, real-header layout and exact differential tests cover the swap. No intentional differences. |
