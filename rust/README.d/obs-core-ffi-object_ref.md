# `obs-core::ffi::object_ref`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-object-ref.c.h` | `obs-core::ffi::object_ref` | Thin export over the shared block `obs-core::control_block` (#7689; see `libobs/obs-context-setup.c.h`). `obs_object_get_ref()` and `obs_object_release()`. After shutdown a release warns first, even for NULL. `obs-object-ref-fields.c.h` is the one accessor that reads `context.control` and runs the stored `context.destroy`. No intentional differences. |
