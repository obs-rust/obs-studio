# `obs-core::module_type_queries`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-module-type-queries.c.h` | `obs-core::module_type_queries` | Public core/legacy type queries preserve false for NULL handles and exact enum equality. A private C field-address adapter avoids copying the module layout; Tier 3 checks the real enum representation and original C over arbitrary type words. Existing module-load C tests remain unchanged. |
