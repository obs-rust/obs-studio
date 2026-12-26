# `obs-core::global_getters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-core-global-getters.c.h` | `obs-core::global_getters` | Swapped in hybrid `libobs` (group `libobs.ported-core-global-getters`). Borrowed locale, signal-handler and procedure-handler pointers: `obs_get_locale`, `obs_get_signal_handler`, `obs_get_proc_handler`. Private typed field-pointer adapters retain the C core layout and initialized-core precondition (C dereferences `obs` directly); null fields remain null, with no allocation, lock or reference acquisition. Tier 2: unchanged actual-library `test_core_global_getters`. Tier 3: verbatim C bodies and production adapter bodies over test-owned pointer slots, exact identity over nulls, aliases and randomized field changes. No public layout is mirrored; Tier 4 does not apply. |
