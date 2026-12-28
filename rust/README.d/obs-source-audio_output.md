# `obs-source::audio_output`, shims in `obs-source-seam::ffi::source_audio_output`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-audio-output.c.h` | `obs-source::audio_output`, shims in `obs-source-seam::ffi::source_audio_output` | Swapped in hybrid `libobs` (group `libobs.ported-source-audio-output`); Tier 3 in `obs-source-seam/tests/source_seam/audio_output_parity.rs`. #7708: a source's input buffers and their timing (`audio_input_buf`, `audio_ts`, `timing_adjust` and the other fields `audio_buf_mutex` guards) have one owner, `obs-core::ffi::source_audio_buffers`: a guard that holds the mutex until it is dropped. The fields stay in `struct obs_source`, because the unchanged C tests write them there; C gives their offsets (`libobs/obs-source-audio-buffers-fields.c.h`). `ci/test_audio_buffers_field_access.py` lists the C that still names them: the audio tick, the monitoring mix, and the files that create and destroy a source | None. |
