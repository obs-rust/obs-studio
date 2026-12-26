# `obs-core::canvas_scene`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-canvas-scene.c.h` | `obs-core::canvas_scene` | Canvas scene creation/removal (#4246), stacked on extraction #4244. Safe host core preserves source creation arguments, context-data identity and source removal order. C retains private layouts through real-header adapters; the original wrappers remain in the C reference. Tier 1 mirrors `canvas_scene_remove_and_move`; Tier 3 compares both wrappers, complete fixture state and call counts with real C objects and bounded random names/removal counts. Unchanged Tier 2: `test_scene_canvas_characterization`. No defined-input behavior differences; a failed source creation returns null rather than dereferencing null. No protocol surface. |
