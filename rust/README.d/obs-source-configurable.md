# `obs-source::configurable`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-configurable.c.h` | `obs-source::configurable` | #5117: `obs_source_configurable()` answers true only for a source with live data and either property callback, never calling either one or consulting the type registry; a NULL source logs its `LOG_DEBUG` line and answers false, a source without data answers false silently. Safe Rust core; the shim reads the existing `obs_source_properties_instance_fields()` adapter after rejecting NULL, so no new layout adapter or link support. The original C (with its `data_valid` macro) moves to the reference-only group `libobs.ported-source-configurable`. The unchanged C characterization runs against hybrid and reference libraries; Tier 3 runs the original C and the Rust export over every flag combination with noise-filled sources whose type id is never registered. No intentional differences; Tier 4 does not apply. |
