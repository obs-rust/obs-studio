# `obs-graphics::voltexture_metadata`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/voltexture-metadata.c.h` | `obs-graphics::voltexture_metadata` | Hybrid replacement for volume texture width, height, depth and color-format getters. No intentional differences: context-before-pointer validation, exact debug diagnostics and zero/GS_UNKNOWN defaults, pointer identity and exactly-once backend results are preserved. Private layouts stay in the real C adapter, with standalone Rust-static link support. Tier 1 mirrors the unchanged C characterization; Tier 3 compares the original extracted C, all 23 format values and kills a dispatch-result mutation. |
