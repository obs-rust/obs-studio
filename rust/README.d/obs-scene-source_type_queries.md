# `obs-scene::source_type_queries`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-source-type-queries.c.h` | `obs-scene::source_type_queries` | Swapped in hybrid `libobs`. Public `obs_source_type_is_group` and `obs_source_type_is_scene` preserve NULL, exact byte comparisons, and the first NUL boundary. No structs cross the ABI and no private layout is read. The unchanged C characterization runs against both actual libraries; Tier 3 compares the original extracted C with arbitrary bytes and built-in IDs. No intentional differences; Tier 4 does not apply. |
