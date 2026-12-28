# `obs-source::audio_active_setter`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-audio-active-setter.c.h` | `obs-source::audio_active_setter` | Public atomic source activity setter (#4283), stacked on #4282 characterization/extraction. Preserves NULL diagnostic, sequentially consistent exchange before synchronous notification, repeat suppression, private-source global suppression and global-before-local delivery through the existing calldata primitive. Unchanged actual-library Tier 2; safe Tier 1 and extracted-C sequence parity with mutation check. No intentional differences; Tier 4 does not apply. |
