# `obs-media-io::video_output`

| C source | Rust | Notes |
|---|---|---|
| `libobs/media-io/video-io.c` | `obs-media-io::video_output` | Frames are zeroed; C's `bmalloc` leaves them uninitialized. `close` on a divisor child stops the root and frees only the child; C also frees the parent's cache and mutexes. The stop flag is atomic; C uses a plain `bool`. `connect(NULL)` returns false; C crashes in `get_root`. A null `get_skipped_frames` or `get_total_frames` returns 0; C dereferences the handle. A null `info` or out-pointer to `open` returns `VIDEO_OUTPUT_INVALIDPARAM`; C crashes. A null frame pointer to `lock_frame` returns true and writes nothing; C crashes in `memcpy`. Inputs with an equal conversion share one scaler, so a frame is converted once and copied for the others (#6563); C converts it for each input. `video_scaler_*` stays the FFmpeg C file. |
