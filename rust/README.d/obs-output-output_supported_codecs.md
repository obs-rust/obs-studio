# `obs-output::output_supported_codecs`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-supported-codecs.c.h` | `obs-output::output_supported_codecs` | Public borrowed video/audio codec metadata getters swapped in hybrid libobs (#3958). Preserves NULL diagnostics, absent/empty and arbitrary-byte metadata, pointer identity and unchanged output state. Private field-address adapter with real-header layout checks, Tier 1, differential mutation coverage and unchanged actual-library Tier 2. No intentional differences. |
