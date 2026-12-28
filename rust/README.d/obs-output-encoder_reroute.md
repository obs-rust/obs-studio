# `obs-output::encoder_reroute`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-reroute.c.h` (extracted from `obs-encoder.c.h`) | `obs-output::encoder_reroute` | `obs_encoder_create_rerouted` swapped in hybrid `libobs` (group `libobs.ported-encoder-reroute`, Refs #4413). Keeps the NULL debug diagnostics, the create-only permission (the thread-local stays in `obs-encoder.c.h`), the registry lookup through `find_encoder`, matching against the original info's type and case-insensitive codec, installing the whole replacement table before calling its `create` with the current settings, and passing its result back with no rollback on NULL. A borrowed field adapter keeps the private encoder layout in C. Tier 1 mirrors the unchanged `test_encoder_reroute`; Tier 3 compares exact traces against the original C over the characterized cases and random inputs, plus the real-header view layout and the log lines. No intentional differences; Tier 4 does not apply. |
