# `obs-core::module_metadata`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-module-metadata.c.h` | `obs-core::module_metadata` | Swapped in hybrid `libobs` (#3866). Nine read-only module getters retain borrowed pointer identity and NULL values. Name prefers a non-NULL metadata display name (including empty), then the module callback; author and description always use their callbacks. Private C field-address accessors keep the opaque module layout in C. No intended behavior differences. Tier 1 mirrors `test_module_metadata`; Tier 3 compares all getters and callback counts with the extracted original C, including every presence combination and arbitrary bounded byte buffers. No public struct layout crosses this seam. |
