# `obs-output::encoder_counters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-counter-getters.c.h` | `obs-output::encoder_counters` | Public encoded-frame and pause-offset getters. No intended behavior differences: NULL returns zero; only encoded frames logs, with the historical `obs_output_get_encoded_frames` name. C supplies borrowed field addresses through a private view, avoiding a Rust copy of the encoder layout. Real-header layout and exact differential tests cover the view, full-width counters, NULL logging and unchanged state; unchanged `test_encoder_counter_getters` exercises both libraries. |
