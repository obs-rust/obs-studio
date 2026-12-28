# `obs-source::push_hotkeys`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-push-hotkeys.c.h` | `obs-source::push_hotkeys` | Timestamped push-to-mute/talk callbacks, via private clock, queue and user-flag adapters. Static C registration delegates to the hidden Rust dispatch; the C reference keeps the original callback bodies. No intentional differences. Tier 1 mirrors `test_source_push_hotkeys`; Tier 3 compares deterministic clock/lock/append/unlock order, prior flags, typed actions and final flags over exhaustive short and generated sequences. |
