# `obs-core::canvas_render`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-canvas-render.c.h` | `obs-core::canvas_render` | Swapped in hybrid libobs (#4700): delegates exactly once to the existing view renderer using the canvas channel field adapter. GPU-free Tier 1 and original-C Tier 3 trace/state parity, unchanged actual-library Tier 2. NULL canvas is outside the C valid domain; no intentional behavior differences. |
