# `obs-output::encoder_preferred_format`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-preferred-format.c.h` | `obs-output::encoder_preferred_format` | Public preferred-video-format getter. Preserves stored video format bits, NULL/audio defaults and unchanged encoder state. Borrowed field addresses keep the private layout in C; Tier 1 mirrors existing characterization, with real-header view layout and exact differential coverage. |
