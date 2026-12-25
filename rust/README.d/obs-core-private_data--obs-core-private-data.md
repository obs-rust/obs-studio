# `obs-core::private_data`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-core-private-data.c.h` | `obs-core::private_data` | `obs_set_private_data` clears before optional apply; `obs_get_private_data` retains exactly once. The private field seam preserves core-owned storage and the initialized-core precondition. Identity, defaults, NULL/empty replacement and self-assignment match unchanged `test_core_private_data`; Tier 1 mirrors its four cases and Tier 3 compares the original C wrappers over real-header storage, including ownership after shutdown. No intentional differences. |
