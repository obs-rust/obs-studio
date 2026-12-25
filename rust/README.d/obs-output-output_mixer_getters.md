# `obs-output::output_mixer_getters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-mixer-getters.c.h` | `obs-output::output_mixer_getters` | Public mixer index and full mask queries swapped in hybrid libobs (#3963), preserving NULL diagnostics, high-bit masks and immutable state. Private field-address adapter, real-header layout, Tier 1, differential mutation and unchanged Tier 2 coverage. No intentional differences. |
