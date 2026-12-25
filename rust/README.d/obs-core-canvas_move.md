# `obs-core::canvas_move`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-canvas-move.c.h` | `obs-core::canvas_move` | Scene-first remove/insert followed by group migration in scene enumeration order (#4774), following extraction #4799. Safe host core keeps canvas ownership and retained-item enumeration in libobs; private C adapters read scene/item sources after Rust NULL checks. Tier 1 mirrors `test_canvas_move_scene`; Tier 3 compares the original C and Rust ABI with real private layouts, ordered dependency traces and complete state over bounded group masks, item orders, same-canvas moves and reference flags. Unchanged Tier 2 also covers scene/canvas characterization and destroy/ref ownership. No defined-input differences; NULL scene/destination are safe no-ops. No protocol surface. |
