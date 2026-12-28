# `obs-core::ffi::canvas_ref`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-canvas-ref.c.h` | `obs-core::ffi::canvas_ref` | Thin export over the shared block `obs-core::control_block` (#7689; see `libobs/obs-context-setup.c.h`). The five canvas reference helpers (#4154). Tier 3 excludes signed count overflow. No intentional differences. |
