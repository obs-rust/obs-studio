# `obs-graphics::planar_capability_queries`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/graphics-planar-capability-queries.c.h` | `obs-graphics::planar_capability_queries` | Swapped in hybrid `libobs` (Refs #5218; prerequisite #5217). Safe Rust checks context and optional NV12/P010 callbacks before dispatch through the existing device-query seam and shared demand-linked support archive. Unchanged fake-device Tier 2 characterization, Tier 1 mirrors and Tier 3 original-C differential sequences preserve exact diagnostics, independent dispatch, results and device identity. No host GPU assumptions or intentional differences; Tier 4 does not apply. |
