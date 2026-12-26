# `obs-source::source_icon_type`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-icon-type-getter.c.h` | `obs-source::source_icon_type` | Registry icon metadata preserves every registered value and UNKNOWN for missing IDs. Thin Rust C ABI shim calls the ported registry lookup (`obs-source::info_lookup`), checks its result before borrowing the icon field through a private C adapter, and delegates to the safe core. Existing registration-size Tier 2 tests remain unchanged; Tier 3 compares all 15 icons and unknown IDs with the original C, both over the ported lookup. A NULL ID gives UNKNOWN through the lookup's NULL check. No protocol change. |
