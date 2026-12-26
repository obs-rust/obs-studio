# `obs-output::service_handler_getters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-service-handler-getters.c.h` | `obs-output::service_handler_getters` | Hidden borrowed signal/procedure handlers swapped in hybrid libobs (#5002; parent #3840). Preserves exact NULL diagnostics, independent nullable handlers, pointer identity and unchanged service bytes. Guarded real field adapter, real-header layout, Tier 1, C-oracle differential/mutation and unchanged C characterization via declaration-only Rust-static mode. No intentional differences; Tier 4 does not apply. |
