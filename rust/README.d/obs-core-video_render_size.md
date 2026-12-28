# `obs-core::video_render_size`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-video-render-size.c.h` | `obs-core::video_render_size` | Private callback bridge preserves depth disable, GS_NEITHER, orthographic float conversions, viewport signed conversions and call order. Unchanged C characterization reused against Rust; exact C-oracle parity over boundaries and arbitrary dimensions. No intentional differences. |
