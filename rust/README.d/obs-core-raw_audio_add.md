# `obs-core::raw_audio_add`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-raw-audio-add.c.h` | `obs-core::raw_audio_add` | Swapped in hybrid `libobs` (group `libobs.ported-raw-audio-add`). Registration forwards the full size_t mix, the conversion pointer and unchanged callback/parameter identities exactly once to the existing audio-output connect, using the public main-audio getter, and ignores its result as the C does; the duplicate and mix range checks stay in media-io. Preserves the initialized-core precondition and NULL audio behavior. Tier 1 mirrors all seven `test_raw_audio_add` cases in the Core state binary; Tier 3 compares original-C arguments, call count and registration state with real-header boundary layouts (`struct audio_convert_info` included). Unchanged Tier 2 replays against both libraries. No intentional behavior differences; Tier 4 does not apply. |
