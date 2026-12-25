# `obs-core::ffi::weak_object_refs`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-weak-object-refs.c.h` | `obs-core::ffi::weak_object_refs` | Thin export over the shared block `obs-core::control_block` (#7689; see `libobs/obs-context-setup.c.h`). Generic weak references. Tier 3 runs bounded operation sequences up to the final free. No intentional differences. |
