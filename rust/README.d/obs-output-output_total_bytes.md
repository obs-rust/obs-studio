# `obs-output::output_total_bytes`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-total-bytes-query.c.h` | `obs-output::output_total_bytes` | Total-bytes query swapped in hybrid libobs (Refs #5208). The hidden `obs_output_total_bytes_fields()` lends the callback slot, delay flags and `context.data` addresses, formed only after the NULL check, so every read happens where the C reads it: NULL diagnostic, callback presence before the atomic delay loads, short-circuit `delay_active`/`delay_capturing`, then one dispatch with the current data and the full `uint64_t`. Safe Tier 1 mirrors, real-header layout, original-C differential (edge matrix plus proptest) and unchanged Tier 2 `test_output_total_bytes_query`; no intentional differences; Tier 4 inapplicable. |
