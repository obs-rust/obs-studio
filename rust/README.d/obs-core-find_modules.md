# `obs-core::find_modules`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-find-modules.c.h` | `obs-core::find_modules` | Swapped in hybrid `libobs` through the existing module-list seam and module-path finder. Preserves registration order, live callback-time path appends, per-path callbacks and host hooks, absent-core behavior and the legacy info2 callback prefix cast. Tier 2 uses unchanged `test_find_modules` and `test_core_module_load`; Tier 3 compares original C traversal and forwarding over real-header TLS fixtures. |
