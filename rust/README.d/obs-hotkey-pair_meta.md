# `obs-hotkey::pair_meta`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-hotkey-pair-meta.c.h` | `obs-hotkey::pair_meta` | Paired name/description setters delegate through the existing registry seams and public single-hotkey setters, without adding a lock. Unknown pairs are no-ops; nullable string pointers and half order are unchanged, and each ID is read immediately before its setter. Tier 1 mirrors `test_hotkey_pair_meta`; Tier 3 probes original-C setter arguments and live second-ID reads; Tier 2 replays pair metadata, getters, enumeration and pair steps against both libraries. |
