# `obs-source::replace_missing_file`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-replace-missing-file.c.h` | `obs-source::replace_missing_file` | #5635: `obs_source_replace_missing_file()` calls the callback once with the source's private data, the path and the data argument unchanged; a NULL source logs the original debug line, a source without private data does nothing. Safe Rust core with a NULL-checked shim over the missing-files getter's private-layout adapter; unchanged C characterization and original-C differential coverage. No intentional differences (a NULL callback with live data crashes both); Tier 4 does not apply. |
