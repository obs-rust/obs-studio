# `obs-core::video_init`, shims in `obs-core::ffi::video_init`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-video-init.c.h` | `obs-core::video_init`, shims in `obs-core::ffi::video_init` | #6475: `obs_init_video()` and `stop_video()` swapped in hybrid `libobs` (group `libobs.ported-obs-video-init` keeps the original for the C reference). The two frame intervals from the caller's `fps_num`/`fps_den` (`util_mul_div64()`), then the main canvas reset so it stays first in the rendering order, then the remaining canvases with their own info, then the host's graphics thread and `thread_initialized`, then the `video_reset` signal; the first step that fails returns `OBS_VIDEO_FAIL` and leaves the flag alone. The teardown stops every mix's video under `mixes_mutex` and joins the thread only when the flag says it exists, clearing it. Both were `static` in `obs.c.h` and stay hidden (`rust-hidden.d`). No intentional differences. |
