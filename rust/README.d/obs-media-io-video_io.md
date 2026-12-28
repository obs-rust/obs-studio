# `obs-media-io::video_io`, `obs-media-io::frame_rate`

| C source | Rust | Notes |
|---|---|---|
| `libobs/media-io/video-io.h` and `frame-rate.h` (header-inline, not swapped) | `obs-media-io::video_io`, `obs-media-io::frame_rate` | No intentional differences. Layout and parity only; the `struct video_data`, `struct video_output_info`, `struct video_scale_info` and `struct media_frames_per_second` layouts are the contract. `ffi::video_io` gives enum values outside the enums the C's result. |
