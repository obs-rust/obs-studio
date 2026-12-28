# `obs-source::defaults`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-defaults.c.h` | `obs-source::defaults` | #5640: `obs_get_source_defaults()` and its unused hidden twin `obs_source_settings()` look the type up with the Rust `get_source_info()`; an unknown ID returns NULL and creates nothing, a known one returns a new caller-owned `obs_data_t` filled by `get_defaults2(type_data, settings)`, else `get_defaults(settings)`, else left empty. Safe Rust core; the shim reads the callbacks through the properties getter's existing `obs_source_properties_info_fields()` adapter. Unchanged C characterization (`test_source_defaults`, `test_source_info_lookup`) and original-C differential coverage over the real registry adapter. No intentional differences; Tier 4 does not apply. |
