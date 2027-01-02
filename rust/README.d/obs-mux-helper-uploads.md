# `obs-mux-helper::uploads`

| C source | Rust | Notes |
|---|---|---|
| `plugins/obs-ffmpeg/ffmpeg-mux/mux-ffmpeg.c.h` (the HLS uploads) | `obs-mux-helper::uploads` | No C original decides this: FFmpeg sent each file itself and did not check the answers. An HLS stream over HTTP sends each file with one request over one libcurl connection and waits for the answer, at most 15 s for each file and 15 s in all once the packets end, and a lost end is an error at exit (#8322). The certificate of an HTTPS server is verified; FFmpeg does not verify it by default. The C adapter collects each file (`io_open`, `io_close2`) and makes the request; the Rust core decides the time limits and the exit code. |
