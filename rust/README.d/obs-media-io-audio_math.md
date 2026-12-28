# `obs-media-io::audio_math`

| C source | Rust | Notes |
|---|---|---|
| `libobs/media-io/audio-math.h` (header-inline, not swapped) | `obs-media-io::audio_math` | No intentional differences. `mul_to_db` and `db_to_mul` call the platform `log10f`/`powf` like the header, so parity is exact bit equality on each platform. |
