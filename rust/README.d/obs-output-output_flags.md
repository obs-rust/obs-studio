# `obs-output::output_flags`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-flags.c.h` | `obs-output::output_flags` | Public output flags query swapped in hybrid libobs; preserves every stored bit, NULL diagnostics and unchanged output state. Discovered private field adapter, real-header layout checks, Tier 1, differential mutation checks and unchanged Tier 2 characterization against both libraries. No intentional differences; Tier 4 does not apply. |
