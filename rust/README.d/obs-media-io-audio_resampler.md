# `obs-media-io::audio_resampler`

| C source | Rust | Notes |
|---|---|---|
| `libobs/media-io/audio-resampler-ffmpeg.c.h` | `obs-media-io::audio_resampler` | Rust owns the opaque wrapper, sample-buffer capacity, compensation sequencing, timestamp offsets and frame accounting. FFmpeg retains its SIMD kernels and allocation through the thin version-sensitive C kernel adapter. The unchanged public API characterization runs against both libobs implementations; the Media I/O harness mirrors its assertions and compares the original wrapper against the Rust ABI with a deterministic kernel double. No intentional behavior change. |
