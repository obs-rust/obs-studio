# `obs-output::output_identity`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-identity-getters.c.h` | `obs-output::output_identity` | Public instance ID and type-data getters swapped in hybrid libobs (#3974). Preserves NULL diagnostics, borrowed pointer identity, absent and arbitrary-byte IDs and unchanged output state. Discovered private field adapter, real-header layout checks, Tier 1 and differential mutation coverage, unchanged Tier 2 against both libraries. |
