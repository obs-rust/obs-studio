# `obs-core::canvas_readonly_getters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-canvas-readonly-getters.c.h` | `obs-core::canvas_readonly_getters` | Swapped in hybrid `libobs` (#3860): `obs_canvas_get_name`, `_get_uuid`, `_get_signal_handler` and `_has_video` read borrowed fields through a private field-address seam. C retains the canvas layout. NULL field values and pointer identity are preserved; a non-NULL canvas is required, and mix presence does not require a video output. Tier 1 mirrors the C characterization; Tier 2 runs it unchanged against both actual libraries; Tier 3 measures every seam field against the real header and compares randomized fields, exact pointers and unchanged canvas state. No intended differences. |
