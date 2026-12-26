# `obs-source::audio_input_path`, shims in `obs-source-seam::ffi::source_audio_input_path`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-audio-input-path.c.h` | `obs-source::audio_input_path`, shims in `obs-source-seam::ffi::source_audio_input_path` | Swapped in hybrid `libobs` (group `libobs.ported-source-audio-input-path`); Tier 3 in `obs-source-seam/tests/source_seam/audio_input_path_parity.rs`. `resample_offset` goes through the owner of the input buffers (`libobs/obs-source-audio-output.c.h` below) | The seam copies the filter's packet after it takes `audio_mutex`, and the C just before. No effect: `filter_mutex` is held for both. |
