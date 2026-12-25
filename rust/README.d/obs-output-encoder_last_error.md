# `obs-output::encoder_last_error`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-last-error.c.h` | `obs-output::encoder_last_error` | Swapped in hybrid `libobs` (group `libobs.ported-encoder-last-error`). `obs_encoder_get_last_error` preserves the NULL default and exact diagnostic, borrowed NULL/empty/arbitrary-byte message pointer identity, independent encoders and unchanged state. C supplies only the private field address, without a Rust mirror of `struct obs_encoder`. Real-header view layout checks, Tier 3 randomized parity with persistence disabled and a mutation check, and unchanged `test_encoder_last_error_getter` against both actual libraries cover the swap. No intentional differences; no ownership or locking changes. |
