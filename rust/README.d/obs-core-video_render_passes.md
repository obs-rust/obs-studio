# `obs-core::video_render_passes`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-video-render-passes.c.h` | `obs-core::video_render_passes` | Mix canvas copy and conversion pass orchestration through synchronous graphics callbacks; hidden ABI with no shared layouts. Preserves ignored begin-pass failure and framebuffer sRGB reset to false. Unchanged C recording assertions exercise the Rust replacement; Tier 3 compares original C and Rust call traces. Internal helpers only: no GPU image-quality or Tier 4 claim. |
