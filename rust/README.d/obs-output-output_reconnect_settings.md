# `obs-output::output_reconnect_settings`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-reconnect-settings.c.h` | `obs-output::output_reconnect_settings` | Exact signed retry-count and retry-seconds stores through private borrowed C fields. Preserves the NULL guard and diagnostic, with unchanged reconnect policy. Tier 1 setter cases, real-header field layout, Tier 3 signed edges/randomized replacement sequences and unchanged surrounding bytes; existing reconnect-route, stop and delay Tier 2 coverage. No intentional differences. |
