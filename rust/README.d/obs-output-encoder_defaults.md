# `obs-output::encoder_defaults`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-defaults.c.h` | `obs-output::encoder_defaults` | Fresh caller-owned defaults by ID and active instance info swapped in hybrid libobs (Refs #5154). Preserves optional legacy-before-modern dispatch, exact type data and NULL diagnostic. Safe Tier 1 mirrors, real-header layout, original-C differential/mutation coverage and unchanged Tier 2; no intentional differences. |
