# `obs-output::encoder_priming_samples`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-priming-samples.c.h` | `obs-output::encoder_priming_samples` | Installed callback dispatch swapped in hybrid libobs (Refs #4795). Preserves absent-callback zero, exactly one call with the borrowed context data including NULL, full-width results and unchanged encoder state. Safe Tier 1 mirrors, real-header adapter layout, original-C differential mutation coverage and unchanged Tier 2; no intentional differences. |
