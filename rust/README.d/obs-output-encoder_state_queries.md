# `obs-output::encoder_state_queries`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-state-queries.c.h` | `obs-output::encoder_state_queries` | Public active and paused queries swapped in hybrid libobs (#3992). Preserves independent atomic flags, NULL debug diagnostics and unchanged state. The flags go through their owner, `obs-core::ffi::encoder_state` (#7706). Tier 1 and differential mutation coverage, and unchanged actual-library Tier 2. No intentional differences. |
