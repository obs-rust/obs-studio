# `obs-source::filter_relationship_getters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-filter-relationship-getters.c.h` | `obs-source::filter_relationship_getters` | Borrowed parent/target getters preserve pointer identity, NULL defaults and exact debug logs. No source-type validation, lock or reference acquisition. Private field-pointer seam avoids mirroring `obs_source`. Unchanged actual-library C characterization, real-header view layout and Tier 3 check pointer identity and complete fixture immutability. No intentional differences; Tier 4 not applicable. |
