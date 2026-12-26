# `obs-core::module_load_all`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-module-load-all.c.h` | `obs-core::module_load_all` | The deprecated `obs_load_all_modules`/`obs_load_all_modules2` stay intentional no-ops: no startup, module discovery, loading, allocation, logging or state change, and the optional failure info (count, pointer array, strings) is never dereferenced. Tier 1 mirrors unchanged `test_module_load_all`; Tier 3 compares the original C over random caller counts and NULL. No intentional differences; Tier 4 does not apply. |
