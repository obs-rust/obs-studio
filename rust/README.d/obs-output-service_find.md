# `obs-output::service_find`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-service-find.c.h` | `obs-output::service_find` | Hidden first byte-exact match in the C-owned service registry (#5273). Real private projections retain native layouts and borrowed pointer identity; lookup is lazy safe Rust, with unchanged external C characterization and original-C differential coverage. |
