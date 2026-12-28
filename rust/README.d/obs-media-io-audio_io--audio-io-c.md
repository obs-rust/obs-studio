# `obs-media-io::audio_io`

| C source | Rust | Notes |
|---|---|---|
| `libobs/media-io/audio-io.c` | `obs-media-io::audio_io` | Swapped on Unix and Windows in hybrid `libobs`. A null input callback is treated as a failed tick; C calls it. A null output callback connects and is skipped at dispatch; C faults on the next dispatch. A removal that shrinks the input list below the loop index is skipped; C reads the stale darray tail. The stop flag is atomic; C uses `os_event_try`. The worker is a Rust thread. Windows locks with a `CRITICAL_SECTION` and registers the MMCSS "Audio" task. The resampler and FFmpeg wrapper stay C. |
