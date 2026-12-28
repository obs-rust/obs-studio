# `obs-core::ffi::weak_object_identity`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-weak-object-identity.c.h` | `obs-core::ffi::weak_object_identity` | Thin export over the shared block `obs-core::control_block` (#7689; see `libobs/obs-context-setup.c.h`). Identity query; NULL names nothing. No intentional differences. |
