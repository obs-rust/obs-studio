# `obs-core::private_data`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-apply-private-data.c.h` | `obs-core::private_data` | `obs_apply_private_data` merges into the core-owned storage without clearing it; NULL settings return before any core access. Reuses the private-data field seam and the existing obs_data_apply. Tier 1 mirrors unchanged `test_apply_private_data` and the dependency order; Tier 3 compares the original C over random merge/default/NULL/empty/self sequences on real-header storage. No intentional differences; Tier 4 does not apply. |
