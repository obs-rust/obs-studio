# `obs-source::ffi::source_weak_refs`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-weak-refs.c.h` | `obs-source::ffi::source_weak_refs` | Thin export over the shared block `obs-core::control_block` (#7689; see `libobs/obs-context-setup.c.h`). `obs_weak_source_addref()` and `obs_weak_source_release()` (#5665). No intentional differences. |
