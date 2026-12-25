# `obs-source::theme_icon`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-theme-icon.c.h` | `obs-source::theme_icon` | Swapped in hybrid `libobs` (group `libobs.ported-source-theme-icon`). `obs_source_get_dark_icon` and `obs_source_get_light_icon` preserve the icon-type lookup, CUSTOM-only second registry lookup, optional callback, exact type_data and borrowed result pointer. Reuses the real-header icon metadata adapter and its Rust-static link support. No intentional differences. Tier 1 mirrors `test_source_theme_icon`; Tier 3 compares the original extracted C and both Rust shims with thread-local registries, exact callback/data/result identity, lookup counts, byte IDs and bounded generated inputs. The unchanged characterization replays against both actual libraries. |
