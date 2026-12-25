# `obs-source::ffi::source_get_weak`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-get-weak.c.h` | `obs-source::ffi::source_get_weak` | Thin export over the shared block `obs-core::control_block` (#7689; see `libobs/obs-context-setup.c.h`). `obs_source_get_weak_source()` (#5228). A source without a control gives NULL. No intentional differences. |
