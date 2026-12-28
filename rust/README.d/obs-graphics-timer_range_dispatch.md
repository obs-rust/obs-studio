# `obs-graphics::timer_range_dispatch`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/timer-range-dispatch.c.h` | `obs-graphics::timer_range_dispatch` | Hybrid Rust replacement for timer-range destroy, begin, end and data dispatch. Preserves context-first guards, silent NULL commands, disjoint-before-frequency diagnostics, unchecked NULL ranges, independent writes even on false, ignored backend command results and backend ownership. Private real-header adapters support native and standalone Rust-static consumers. Tier 1 mirrors `test_timer_range_dispatch`; Tier 3 compares original C, safe core and ABI shims with fixed and randomized cases. No intentional differences; Tier 4 is inapplicable. |
