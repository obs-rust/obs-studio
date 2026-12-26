# `obs-source::type_id_getters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-type-id-getters.c.h` | `obs-source::type_id_getters` | Registered type and borrowed ID getters preserve NULL defaults, exact diagnostics, pointer identity across context renaming and unchanged source state. Private member-address adapters, real-header enum checks and original-C differential parity cover the swap. No intentional differences. |
