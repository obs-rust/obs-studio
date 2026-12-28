# `obs-output::encoder_extra_data`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-extra-data.c.h` | `obs-output::encoder_extra_data` | Active optional callback dispatch swapped in hybrid libobs (Refs #5118). Preserves the callback/context gate, NULL encoder diagnostic, original pointer identities, nullable outputs, false-with-mutation and full-width sizes. Safe Tier 1 mirrors, real-header layout, original-C differential/mutation coverage and unchanged Tier 2; no intentional differences. |
