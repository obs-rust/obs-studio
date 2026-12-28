# `obs-graphics::image_decode`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/graphics-ffmpeg-decode.c.h` | `obs-graphics::image_decode` | Still-image orchestration in safe Rust; opaque FFmpeg frame/packet ownership, logs and existing size/conversion callbacks stay in the private C adapter. Original extracted C remains in the reference group and the Tier 3 oracle. PNG/JPEG/truncation Tier 2 tests are unchanged. EOF/EAGAIN resends the same packet as before; errors, size rejection, state updates and cleanup order have exact lifecycle differential coverage. No new dependencies. Tier 4 does not apply. |
