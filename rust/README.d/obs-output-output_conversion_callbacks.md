# `obs-output::output_conversion_callbacks`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-conversion-setters.c.h`, `libobs/obs-output-packet-callbacks.c.h` | `obs-output::output_conversion_callbacks` | Conversion guard ordering, exact diagnostics and by-value state updates; packet prepend and first exact-pair removal under the existing C mutex. Private layout adapter, Tier 1 mirrors, real-header layouts, Tier 3 differential and unchanged actual-library Tier 2. One intentional difference (#4754): a NULL output to the packet callback setters logs `obs_output_valid`'s debug line and returns instead of crashing. Tier 4 does not apply. |
