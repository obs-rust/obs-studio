# `obs-source::state_getters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-state-getters.c.h` | `obs-source::state_getters` | Swapped in hybrid libobs (#3985): flags, enabled state and last OBS version preserve stored values, NULL defaults and diagnostics without mutation. Private field-address adapter with a NULL check before access; actual-library C characterization, Tier 1, real-header layout and exact Tier 3 parity. No intentional differences. |
