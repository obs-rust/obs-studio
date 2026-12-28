# `obs-source::ffi::source_refs`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-refs.c.h` | `obs-source::ffi::source_refs` | Thin export over the shared block `obs-core::control_block` (#7689; see `libobs/obs-context-setup.c.h`). `obs_source_addref()` (hidden), `obs_source_release()`, `obs_source_get_ref()` and `obs_weak_source_get_source()` (#5818). After shutdown a non-NULL source gets one warning and is not read. The control, the core check and the destroy go through `obs-source-refs-fields.c.h`, which the Tier 3 view tests hook. Tier 3 compares returns, counts, the destroy, the log and every other byte, and rejects eleven mutants. No intentional differences. |
