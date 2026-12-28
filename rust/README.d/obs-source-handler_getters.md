# `obs-source::handler_getters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-handler-getters.c.h`, `libobs/obs-source-signal-handler.c.h` | `obs-source::handler_getters` | Borrowed procedure handler getter (#4073) and signal handler getter (#5591), preserving pointer identity, absent handlers, NULL diagnostics and unchanged state. Both originals are in the reference-only group `libobs.ported-source-handler-getters`. Live discovered field adapter (signal and procedure addresses) for standalone consumers, real-header layout, Tier 1, differential mutation coverage and unchanged actual-library Tier 2 (`test_source_handler_getters`, `test_source_signal_handler_getter`). The audio-controls oracle's NULL-answering signal handler stand-in is renamed to `oracle_audio_controls_get_signal_handler` so it no longer collides with the Rust export in `obs-tests-core`. No intentional differences; Tier 4 does not apply. |
