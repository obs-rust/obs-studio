# `obs-core::module_failure_info`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-module-failure-info.c.h` | `obs-core::module_failure_info` | Swapped in hybrid `libobs` (#3854). Frees only the failure pointer table, clears that pointer, and deliberately preserves `count` and borrowed string entries. Repeat cleanup is a no-op. No intended behavior differences; null outer pointers remain outside the C contract. Tier 1 ownership tests, real-header layout, Tier 3 exact randomized parity, and unchanged actual-library C characterization against both libraries. |
