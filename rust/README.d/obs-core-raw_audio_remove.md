# `obs-core::raw_audio_remove`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-raw-audio-remove.c.h` | `obs-core::raw_audio_remove` | Swapped in hybrid `libobs` (group `libobs.ported-raw-audio-remove`). Removal forwards the full size_t mix and unchanged callback/parameter identities exactly once to the existing audio-output disconnect, using the public main-audio getter. Preserves the initialized-core precondition and NULL audio behavior. Tier 1 mirrors all five `test_raw_audio_remove` cases in the Core state binary; Tier 3 compares original-C arguments, call count and registration state with real-header boundary layouts. Unchanged Tier 2 replays against both libraries. No intentional behavior differences; Tier 4 does not apply. |
