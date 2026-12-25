# `obs-core::ffi::weak_object_expired`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-weak-object-expired.c.h` | `obs-core::ffi::weak_object_expired` | Thin export over the shared block `obs-core::control_block` (#7689; see `libobs/obs-context-setup.c.h`). Expiry query; NULL is expired. Tier 3 over any native-long count. No intentional differences. |
