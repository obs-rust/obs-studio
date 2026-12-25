# `obs-source::audio_mixers_getter`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-audio-mixers-getter.c.h` | `obs-source::audio_mixers_getter` | Swapped in hybrid libobs; NULL logs the exact debug diagnostic and returns zero. Sources without audio return zero silently unless they own their info ID. The getter preserves all 32 mixer bits and field-read order through live scalar adapters. Unchanged Tier 2: `test_source_audio_mixers_getter`. Tier 3 compares the original C getter and predicate, return values, whole source bytes, scalar ABI and isolated diagnostics. No intentional differences. |
