# `obs-core::core_cmdline_getter`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-core-cmdline-getter.c.h` | `obs-core::core_cmdline_getter` | Swapped in hybrid `libobs` (group `libobs.ported-core-cmdline-getter`). Public `obs_get_cmdline_args` copies the stored count and borrowed argument-table pointer without normalization, allocation or dereferencing the table. The setter and shutdown keep ownership. Tier 1 mirrors the actual-library characterization; unchanged Tier 2 `test_core_cmdline_getter`, real-public-header layout checks and randomized C-oracle parity cover the by-value ABI and pointer identity. Tier 4 does not apply. |
