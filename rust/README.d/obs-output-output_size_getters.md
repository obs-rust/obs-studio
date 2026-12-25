# `obs-output::output_size_getters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-size-getters.c.h` | `obs-output::output_size_getters` | Width/height and indexed wrappers through opaque private accessors. Preserves NULL/non-video diagnostics before bounds checks, encoder versus video fallback, independent scaled axes and unchanged output state. Tier 1 and original-C differential coverage; unchanged Tier 2 characterization. No intentional differences; Tier 4 does not apply. |
