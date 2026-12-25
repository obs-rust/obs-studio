# `obs-output::output_video_encoder_getter`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-video-encoder-getter.c.h` | `obs-output::output_video_encoder_getter` | Borrowed indexed video encoder lookup through an opaque private C accessor. Preserves NULL diagnostics before bounds validation, every slot, pointer identity and unchanged output state. Tier 1 and original-C differential coverage; unchanged Tier 2 characterization. No intentional differences; Tier 4 does not apply. |
