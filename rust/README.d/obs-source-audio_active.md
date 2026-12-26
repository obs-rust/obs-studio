# `obs-source::audio_active`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-audio-active.c.h` | `obs-source::audio_active` | Public source audio activity query, swapped in hybrid libobs (#4018). Preserves the sequentially consistent atomic load, NULL default and exact diagnostic without mutation. Private field-address adapter with NULL checked before access; actual-library C characterization, Tier 1, real-header atomic layout and exact Tier 3 parity. No intentional differences; Tier 4 does not apply. |
