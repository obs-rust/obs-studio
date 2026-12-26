# `obs-source::type_info`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-type-info.c.h` | `obs-source::type_info` | Borrowed source-type name, exact output flags and properties-callback presence through the shared source-info lookup. Safe Tier 1 characterization, real-header snapshot layout, original-C differential/mutation checks and unchanged actual-library Tier 2 cover the swap. One lookup per query; names invoke exactly one callback with unchanged data and preserve nullable borrowed identity. No wrapper-specific ID policy or intentional behavior difference; Tier 4 inapplicable. |
