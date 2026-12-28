# `obs-source::type_data`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-type-data.c.h` | `obs-source::type_data` | Borrowed source type-data getter through a private member-address adapter. Preserves exact stored pointers, stored NULL, NULL-source debug diagnostics and unchanged source state. Real-header layout, generated C differential parity and unchanged partial-registration tests cover the port. No intentional differences. |
