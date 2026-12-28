# `obs-output::output_handler_getters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-handler-getters.c.h` | `obs-output::output_handler_getters` | Public borrowed signal and procedure handler getters swapped in hybrid libobs (#4026), preserving NULL diagnostics, pointer identity, absent handlers and unchanged state. Discovered private field adapter, standalone Rust-static support, real-header layout, Tier 1 and differential mutation coverage, and unchanged actual-library Tier 2. No intentional differences; Tier 4 does not apply. |
