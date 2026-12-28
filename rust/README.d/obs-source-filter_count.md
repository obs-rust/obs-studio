# `obs-source::filter_count`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-filter-count.c.h` | `obs-source::filter_count` | Swapped in hybrid `libobs`. Returns the stored `size_t` filter count without mutation; NULL returns zero and logs the unchanged getter diagnostic. The real private-layout adapter rejects NULL at the Rust boundary before taking member addresses. Existing filter-removal and leaked-scene C fixtures remain unchanged. Tier 3 checks full-width counts, source immutability, NULL logs and adapter layout. No intentional differences. |
