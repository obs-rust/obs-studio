# `obs-output::output_reconnect_callback`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-reconnect-callback.c.h` | `obs-output::output_reconnect_callback` | Callback/data replacement through a borrowed private record. NULL callback clears both fields, including supplied non-NULL data; live callbacks retain NULL data. Tier 1 characterization mirror, real-header layout/accessor checks, exact differential sequences, and unchanged actual-library C tests. One intentional difference (#4754): a NULL output logs `obs_output_valid`'s debug line and returns instead of crashing. |
