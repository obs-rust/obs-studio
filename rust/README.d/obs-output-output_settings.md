# `obs-output::output_settings`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-settings.c.h` | `obs-output::output_settings` | Retained settings getter; preserves pointer identity, one added reference and NULL diagnostics. Unchanged C characterization, safe Tier 1 tests and differential lifetime coverage against the original C. No intentional differences. |
