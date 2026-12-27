# `obs-core::canvas_set_name`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-canvas-set-name.c.h` | `obs-core::canvas_set_name` | Canvas rename orchestration (#4276): unchanged refusals, context hash-table selection, local/global payload and cleanup order. The signals carry the old and the new name the context rename hands out, and the unchanged-name check reads the name under `rename_cache_mutex` (#7768, both libraries); `test_canvas_rename_threads` renames one canvas from two threads. C owns opaque fields through one-step adapters. Tier 1 mirrors direct C setter characterization; Tier 3 compares the original C and the Rust ABI with shared traced dependencies, including callback mutations. Unchanged actual-library Tier 2 covers name-table and signal integration. No intentional differences. |
