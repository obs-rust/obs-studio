# `obs-graphics::image_orientation`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/graphics-ffmpeg-orientation.c.h` | `obs-graphics::image_orientation` | Decoded-frame orientation selection (#4432), stacked on extraction #4431. Rust preserves legacy case-sensitive Orientation metadata precedence (including zero, invalid and out-of-range atoi results), validates side-data length and copies all nine native-endian matrix elements. Rust calls thin private C adapters over the existing FFmpeg bindings and version-specific converter; no new dependency or AVFrame layout in Rust. A tests.d link-support fragment links the real adapter into Rust-static consumers. The C selector stays reference-only in libobs.ported-image-orientation. Tier 1 and differential modules share obs-tests-graphics; both selector branches compile over test doubles, with real EXIF conversion coverage requiring an FFmpeg 8.1 environment. No intentional behavior differences for valid FFmpeg frames. |
