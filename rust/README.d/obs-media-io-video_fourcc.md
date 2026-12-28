# `obs-media-io::video_fourcc`

| C source | Rust | Notes |
|---|---|---|
| `libobs/media-io/video-fourcc.c` | `obs-media-io::video_fourcc` | No intentional differences. `enum video_format` crosses the C ABI as a `c_int`, like `serialize_seek_type` in obs-util. |
