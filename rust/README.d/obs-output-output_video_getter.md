# `obs-output::output_video_getter`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-video-getter.c.h` | `obs-output::output_video_getter` | `obs_output_video` swapped in hybrid libobs (Refs #5108). Raw outputs borrow their own video without touching encoder slots; encoded outputs return the already Rust-backed `obs_encoder_video` of `obs_output_get_video_encoder`, keeping first-occupied-slot, FPS-override and downstream NULL/wrong-type diagnostics, with no raw fallback. Flags and raw video come through the existing size-getter adapters, so no new layout adapter. Tier 1 mirrors, original-C differential over real-header fixtures and unchanged Tier 2; no intentional differences, Tier 4 does not apply. |
