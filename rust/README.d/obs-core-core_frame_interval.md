# `obs-core::core_frame_interval`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-core-frame-interval.c.h` | `obs-core::core_frame_interval` | Swapped in hybrid `libobs` (group `libobs.ported-core-frame-interval`). Public `obs_get_frame_interval_ns` reads the stored full-width nanosecond interval without conversion or clock access. Private field adapters keep the real core layout in C; the shim checks core presence before obtaining a member address. Tier 1 mirrors the initial-value lifecycle characterization and adds scalar boundaries; Tier 2 runs unchanged actual-library `test_core_frame_interval` against both libraries; Tier 3 compares the original C getter and production adapters over real-header fixtures, arbitrary intervals, repeated reads and unchanged state, with scalar layout checks. C requires an initialized core; Rust additionally returns zero for an absent core without invoking the field accessor. No defined C behavior changes; Tier 4 does not apply. |
