# `obs-media-io::audio_io`

| C source | Rust | Notes |
|---|---|---|
| `libobs/media-io/audio-io.h` inlines (header-inline, not swapped) | `obs-media-io::audio_io` | No intentional differences. Layout and parity only; the `struct audio_data`, `struct audio_output_data`, `struct audio_output_info` and `struct audio_convert_info` layouts are the contract. `ffi::audio_io` gives enum values outside the enums the C's result (`enum speaker_layout` skips 7). `audio_frames_to_ns` and `ns_to_audio_frames` call `obs-util::util_uint64::mul_div64` and panic where it does: a sample rate of 0 to `audio_frames_to_ns`, and on MSVC x64 a result past 64 bits. |
