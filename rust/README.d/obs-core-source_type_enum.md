# `obs-core::source_type_enum`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-type-enum.c.h` | `obs-core::source_type_enum` | Ordered borrowed source/input registry IDs, exact size_t bounds, independently optional input outputs and unversioned-last alias writes. Reuses the existing core accessor; private field-address adapters retain the C layout. Safe Tier 1 characterization, original-C differential/mutation checks, real-header scalar measurements and unchanged hybrid/reference Tier 2 cover the swap. No intentional differences; Tier 4 inapplicable. |
