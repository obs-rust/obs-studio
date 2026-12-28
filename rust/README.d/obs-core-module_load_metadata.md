# `obs-core::module_load_metadata`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-module-load-metadata.c.h` | `obs-core::module_load_metadata` | Swapped in hybrid libobs (#4279). Preserves manifest paths, ten owned strings, both flags, empty defaults for invalid JSON, absent-file NULL metadata and MODULE_SUCCESS. Private module layout stays behind a C pointer-slot adapter; metadata layout is measured from the real header. Direct C characterization, unchanged module loader caller tests, safe Tier 1 and generated Tier 3 parity retain the original behavior. |
