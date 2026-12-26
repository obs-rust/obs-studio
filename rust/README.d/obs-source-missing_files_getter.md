# `obs-source::missing_files_getter`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-missing-files-getter.c.h` | `obs-source::missing_files_getter` | #5099: callback dispatch preserves NULL-source debug diagnostics, fresh empty owned fallbacks for invalid data or absent callbacks, and callback pointer identity including NULL. Safe Rust core with a NULL-checked private-layout adapter; unchanged C characterization, real-header layout and original-C differential coverage. No intentional differences; Tier 4 does not apply. |
