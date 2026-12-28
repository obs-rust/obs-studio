# `obs-core::canvas_reset_video`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-canvas-reset-video-entry.c.h` | `obs-core::canvas_reset_video` | #5719: the public `obs_canvas_reset_video` admission in safe Rust: NULL info refused before the canvas is read, then `canvas_rules::resets` on the flags (existing getter), then `obs_video_active()` (already Rust), then the C-owned `obs_canvas_reset_video_internal` (mix, graphics and signals) with its result forwarded as is. No new C seam or ABI struct. Tier 1 mirrors the unchanged `test_canvas_reset_video_entry` and reset rules; Tier 2 runs those unchanged against both libraries; Tier 3 compares original C and the shim over real layouts and the recording video-active core, with a recording internal reset, any flags word, activity and result, and a mutant. NULL canvas with non-NULL info keeps the original undefined-input exclusion. No intentional differences; Tier 4 inapplicable. |
