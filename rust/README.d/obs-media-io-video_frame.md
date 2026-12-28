# `obs-media-io::video_frame`

| C source | Rust | Notes |
|---|---|---|
| `libobs/media-io/video-frame.c` (+ `video-frame.h` inlines, not swapped) | `obs-media-io::video_frame` | No intentional differences. Only `video_frame_init` and `video_frame_copy` are swapped; `video_frame_get_linesizes` / `_get_plane_heights` have no C symbol. V210 keeps the C's `ALIGN` to 48, which only rounds to a power of two (width 1280 gives linesize 3424, not 3456). The `u32` math wraps as in C. `VIDEO_FORMAT_NONE`, an unknown format and a zero width or height still reach `bmalloc(0)`, which crashes. `enum video_format` crosses the C ABI as a `c_int`. |
