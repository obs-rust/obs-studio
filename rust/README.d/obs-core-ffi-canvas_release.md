# `obs-core::ffi::canvas_release`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-canvas-release.c.h` | `obs-core::ffi::canvas_release` | Thin export over the shared block `obs-core::control_block` (#7689; see `libobs/obs-context-setup.c.h`). `obs_canvas_release()` (#4817). After shutdown a non-NULL canvas gets one warning and is not read. No intentional differences. |
