# `obs-core::monitoring_device_getter`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-core-monitoring-device.c.h` | `obs-core::monitoring_device_getter` | Borrowed monitoring name and ID with independently optional and aliasable output pointers. Private typed field adapters preserve the C-owned layout; the shim checks the core before taking member addresses. Tier 1 mirrors monitoring getter values from unchanged `test_core_setup_rules_steps`; Tier 3 compares the original C and production adapters with arbitrary pointer values, null fields, replacements, optional outputs and aliased outputs. No public layout or protocol changes; Tier 4 does not apply. |
