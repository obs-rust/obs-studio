# `obs-core::canvas_signals`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-canvas-signals.c.h` | `obs-core::canvas_signals` | Private canvas event helpers swapped in hybrid libobs. Safe Rust constructs fixed 128-byte calldata and controls independent optional global/local routing, privacy gating, global-before-local order and canvas-only source dispatch. The thin bridge resolves each handler at its original dispatch point and shares mutable calldata across callbacks. Original C bodies remain in a reference-only unity group and the differential oracle. Tier 1 mirrors the five unchanged `test_canvas_signals` characterization cases; Tier 3 covers all route combinations, null/arbitrary source tokens, fixed capacity, pointer identity, callback payload mutation and local-handler replacement. No intentional differences; Tier 4 does not apply. |
