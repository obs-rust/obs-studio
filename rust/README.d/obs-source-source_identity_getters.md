# `obs-source::source_identity_getters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-identity-getters.c.h` | `obs-source::source_identity_getters` | UUID and unversioned ID queries return the original borrowed pointers, including NULL fields, with unchanged source state and exact NULL diagnostics. NULL is rejected before the private field-address adapter. Tier 1, real-header layouts, C differential parity and unchanged actual-library Tier 2 cover the port. No intentional differences; no Tier 4 surface. |
