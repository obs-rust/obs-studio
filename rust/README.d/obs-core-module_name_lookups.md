# `obs-core::module_name_lookups`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-module-name-lookups.c.h` | `obs-core::module_name_lookups` | Read-only loaded and disabled module name lookups preserve exact byte comparison, first-match borrowed identity and registry state. Tier 1 mirrors actual-library characterization; Tier 3 compares the verbatim C with bounded byte names and checks real-header field addresses. No intended differences; no protocol surface. |
