# `obs-graphics::image_init`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/graphics-ffmpeg-init.c.h` | `obs-graphics::image_init` | Decoder lifecycle orchestration in safe Rust; private C adapter retains FFmpeg layouts, calls and callback plumbing. C reference retains the original lifecycle. No new dependencies. |
