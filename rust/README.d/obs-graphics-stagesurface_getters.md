# `obs-graphics::stagesurface_getters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/stagesurface-getters.c.h` | `obs-graphics::stagesurface_getters` | Hybrid replacement for the width, height and color-format getters. Safe Rust preserves context-before-surface validation, exact debug diagnostics and defaults, and exactly-once opaque backend dispatch. The private real-header callback adapter is linked into standalone Rust-static consumers. The unchanged C characterization, Graphics category safe-core tests, real-header adapter/enum checks and randomized C-oracle parity cover all three getters. No intentional differences; Tier 4 is inapplicable. |
