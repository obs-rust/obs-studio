# `obs-output::ffi::output_weak_lifetime`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-weak-lifetime.c.h` | `obs-output::ffi::output_weak_lifetime` | Thin export over the shared block `obs-core::control_block` (#7689; see `libobs/obs-context-setup.c.h`). The five weak-output helpers (#4778). Tier 3 excludes signed count overflow. No intentional differences. |
