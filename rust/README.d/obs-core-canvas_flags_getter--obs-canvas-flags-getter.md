# `obs-core::canvas_flags_getter`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-canvas-flags-getter.c.h` | `obs-core::canvas_flags_getter` | Swapped in hybrid libobs (#3940): the stored flags getter returns every uint32 bit without masking or mutation. Every access to the flags of a created canvas goes through this module and is atomic (#7747), because `obs_canvas_remove()` sets the removed bit while other threads read them. Tier 2: unchanged `test_canvas_flags_getter`, and `test_canvas_remove_threads` under ThreadSanitizer. Tier 3: real-header field layout, every single bit and complement, characterized edges and arbitrary uint32 values. No exclusions or intentional differences. |
