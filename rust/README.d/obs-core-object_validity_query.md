# `obs-core::object_validity_query`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-object-validity-query.c.h` | `obs-core::object_validity_query` | Swapped in hybrid `libobs`. Public `obs_obj_invalid` preserves NULL and empty-data validity defaults through a private, NULL-guarded data-slot adapter. Tier 1 mirrors the C characterization; Tier 2 runs unchanged `test_object_validity_query` against both libraries; Tier 3 checks real-header scalar layouts, randomized context states and read-only parity. No public struct is mirrored; Tier 4 does not apply. |
