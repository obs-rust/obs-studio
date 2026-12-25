# `obs-graphics::timer_dispatch`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/timer-dispatch.c.h` | `obs-graphics::timer_dispatch` | Hybrid Rust replacement for timer destroy, begin, end and data dispatch. Preserves context-first checks, silent NULL commands, timer-before-ticks diagnostics, exact opaque forwarding, synchronous arbitrary command order, backend ownership and writes even on false. Private real-header callback adapter supports native and standalone Rust-static consumers. Tier 1 mirrors `test_timer_dispatch`; Tier 3 compares original C and ABI shims, fixed edge cases and randomized calls. No intentional differences; Tier 4 is inapplicable. |
