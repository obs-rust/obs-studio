# `obs-scene::color_space`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-color-space.c.h` | `obs-scene::color_space` | Swapped in hybrid `libobs` (group `libobs.ported-scene-color-space`). Hidden `scene_video_get_color_space` queries video information once through a private C adapter, without mirroring `obs_video_info` in Rust. Missing video info and SDR return sRGB; PQ and HLG return extended Rec.709. Data, count and preferred spaces remain ignored (characterized, not endorsed). The unchanged real-scene C characterization runs against hybrid and C reference; Tier 3 compares the original callback and Rust shim, including query failure, query count, ignored preferences and arbitrary enum values. No intentional differences or new ABI structs. |
