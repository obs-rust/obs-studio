# `obs-graphics::texture_metadata`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/texture-metadata.c.h` | `obs-graphics::texture_metadata` | Hybrid replacement for the texture width, height and color-format getters. No intentional differences: context-before-pointer validation, exact debug diagnostics and zero/GS_UNKNOWN defaults, pointer identity and exactly-once backend results are preserved. Private layouts stay in the real C adapter, with standalone Rust-static link support. Tier 1 mirrors the unchanged C characterization; Tier 3 compares the original extracted C and kills a dispatch-result mutation. |
