# `obs-output::encoder_set_name`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-set-name.c.h` | `obs-output::encoder_set_name` | Public encoder name setter swapped in hybrid libobs. Preserves NULL diagnostics, ignored NULL/empty/equal names and a single context rename without uniquifying. Real private-layout adapter, safe byte comparison, real-header layout and generated C-oracle differential tests; unchanged context-name Tier 2 coverage. No intentional differences. |
