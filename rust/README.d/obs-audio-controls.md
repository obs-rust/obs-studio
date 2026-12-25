# `obs-audio-controls`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-audio-controls.c.h` | `obs-audio-controls` | Swapped in hybrid `libobs`. The fader and volmeter are opaque in the header, so there is no layout test for them. The shim's `obs_audio_info` matches the header struct. The safe core does not call obs. The shim keeps the source, the volume and destroy signals, the capture callback, and the one `bzalloc` the cmocka test counts. A bad fader type frees that allocation. A volmeter stores any type. `obs_fader_db_to_def` returns an unexported curve function. `obs_volmeter_get_nr_channels` reads `obs_source_get_speaker_layout`, which is `sample_info.speakers`. Null `get_nr_channels`, `set_peak_meter_type`, and `db_to_def` still fault. The curves and `obs_mul_to_db` / `obs_db_to_mul` match the C oracle. The meter path runs through the unchanged cmocka test, because the capture callback is file-local and needs a live source. No intentional differences. |
