# `obs-core::control_block`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-service-weak-acquire.c.h`, `libobs/obs-service-weak-release.c.h` | `obs-core::control_block` | C reference only since #7689: the service exports in `obs-output::ffi::service` count on the shared block, so the hidden primitives of #3837 and #3838 are gone from the hybrid. These originals are the Tier 3 oracle for the shared count steps. |
