# `obs-output::output_preferred_size`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-preferred-size.c.h` | `obs-output::output_preferred_size` | Legacy `obs_output_set_preferred_size` wrapper (Refs #4816). Keeps its own NULL debug and non-video warning diagnostics, read through the output size getters' opaque adapters, before delegating unchanged dimensions to `obs_output_set_preferred_size2` (Rust since #6218) at index 0. Tier 1 and original-C differential coverage (log line, delegated call, every output byte); unchanged Tier 2 characterization. No intentional differences; Tier 4 does not apply. |
