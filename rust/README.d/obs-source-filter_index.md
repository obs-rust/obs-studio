# `obs-source::filter_index`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-filter-index.c.h` | `obs-source::filter_index` | Pointer-identity lookup under the original filter mutex, first duplicate wins, absent/empty returns -1. Preserves NULL validation order and exact debug logs. Private C adapters retain field access and locking; unchanged C characterization and real-header differential tests cover state and mutex release. No intentional differences; Tier 4 inapplicable. |
