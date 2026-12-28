# `obs-output::output_protocols`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-protocol-getter.c.h` | `obs-output::output_protocols` | Public borrowed protocol metadata getter swapped in hybrid libobs (#4062). Preserves service flags, NULL diagnostics, missing/empty and arbitrary-byte metadata, pointer identity and unchanged state. Real-header layout, Tier 1, differential mutation coverage and unchanged actual-library Tier 2. No intentional differences. |
