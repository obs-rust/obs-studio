# `obs-core::canvas_set_name`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-canvas-set-name.c.h` | `obs-core::canvas_set_name` | Canvas rename orchestration (#4276): unchanged refusals, context hash-table selection, previous-name copy, local/global payload and cleanup order. C owns opaque fields through one-step adapters. Tier 1 mirrors direct C setter characterization; Tier 3 compares unchanged C and Rust ABI with shared traced dependencies, including callback mutations. Unchanged actual-library Tier 2 covers name-table and signal integration. No intentional differences. |
