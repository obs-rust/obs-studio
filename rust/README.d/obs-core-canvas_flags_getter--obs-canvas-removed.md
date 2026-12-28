# `obs-core::canvas_flags_getter`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-canvas-removed.c.h` | `obs-core::canvas_flags_getter` | Swapped in hybrid libobs (#4079): the public removal query borrows the existing flags field adapter and delegates to `canvas_rules::removed`. The non-null precondition and the unchanged state are preserved; the read is atomic (#7747). Tier 2: unchanged `test_canvas_flags` and `test_canvas_rules_callers`. Tier 3: the original C wrapper and C rule over every bit and complement, edge flags and arbitrary uint32 values. No exclusions or intentional differences. |
