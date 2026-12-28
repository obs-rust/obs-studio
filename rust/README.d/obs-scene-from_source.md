# `obs-scene::from_source`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-from-source.c.h` | `obs-scene::from_source` | Swapped in hybrid `libobs`. Exact scene/group identifier comparisons preserve NULL and cross-kind refusal and borrow the current context pointer without reference changes. Private C field adapters retain the source layout. Unchanged C characterization and original-C differential tests cover pointer identity, reloads and complete source/reference-control immutability. No intentional differences. |
