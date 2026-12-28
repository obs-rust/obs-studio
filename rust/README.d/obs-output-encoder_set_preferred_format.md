# `obs-output::encoder_set_preferred_format`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-set-preferred-format.c.h` | `obs-output::encoder_set_preferred_format` | Public preferred-video-format setter. Preserves silent NULL and non-video no-ops, stores exact format bits and leaves every other encoder field unchanged. Real-header writable view layout and exact C differential coverage; unchanged encoder characterization exercises both libraries. No intentional differences. |
