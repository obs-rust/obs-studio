# `obs-output::encoder_state_queries`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-state-queries.c.h` | `obs-output::encoder_state_queries` | Public active and paused queries swapped in hybrid libobs (#3992). Preserves independent atomic flags, NULL debug diagnostics and unchanged state. Private field-address adapter, real-header layout, Tier 1 and differential mutation coverage, and unchanged actual-library Tier 2. No intentional differences. |
