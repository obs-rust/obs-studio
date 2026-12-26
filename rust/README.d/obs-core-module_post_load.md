# `obs-core::module_post_load`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-module-post-load.c.h` | `obs-core::module_post_load` | #4674: host hook before live loaded-list callback dispatch. Reuses `enum_modules::enumerate` and the opaque module-list seam; NULL callbacks are skipped, flags never filter membership, and successors/callbacks are read live. Original-C differential covers order, repeat dispatch, callback/host mutations and untouched unrelated storage. No intended differences on defined inputs; no private record layout is mirrored. |
