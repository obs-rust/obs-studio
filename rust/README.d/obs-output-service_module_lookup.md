# `obs-output::service_module_lookup`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-service-module-lookup.c.h` | `obs-output::service_module_lookup` | #3839: enabled/disabled list selection, next link, service count/id and load state. C supplies both global roots without selection; Rust reads the unchanged private module layout, checked field by field against `obs-internal.h`. No intended differences on defined C inputs; NULL modules and out-of-range id indexes are excluded as C UB. |
