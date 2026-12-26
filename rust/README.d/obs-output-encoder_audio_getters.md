# `obs-output::encoder_audio_getters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-audio-getters.c.h` | `obs-output::encoder_audio_getters` | Public sample-rate, frame-size and mixer-index getters swapped in hybrid libobs. Reuses the existing sample-rate route; preserves NULL debug logs, wrong-type warnings with the encoder name, media absence before stored rate, lazy media fallback and full-width independent sizes. Borrowed field addresses keep the private layout in C and the name is borrowed as char *const *. Real-header layout checks, exact diagnostic and value differential tests, mutation evidence and unchanged actual-library characterization cover both implementations. No intentional differences. |
