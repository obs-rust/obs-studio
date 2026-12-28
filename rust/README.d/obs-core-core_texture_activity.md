# `obs-core::core_texture_activity`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-core-texture-activity.c.h` | `obs-core::core_texture_activity` | Swapped in hybrid `libobs` (group `libobs.ported-core-texture-activity`). Public NV12/P010 texture-activity queries preserve false results without a core, main canvas or mix and return each stored flag independently. Rust checks every owner before field access. Tier 1 mirrors the unchanged actual-library C characterization; Tier 2 runs it against both libraries; Tier 3 uses original C and discovered adapters over real-header fixtures, all owner/flag combinations, randomized parity, layout and unchanged-state checks. No behavior changes; Tier 4 does not apply. |
