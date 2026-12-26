# `libobs/obs-output-output-caption-text1.c.h`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-output-caption-text1.c.h` | C extraction; Rust swap tracked in #5393 | `obs_output_output_caption_text1` moved verbatim from `obs-output.c.h` into `libobs.core-output`. The actual-library `test_output_caption_text1` characterizes NULL diagnostics and early return, inactive/reconnecting gating, sparse tracks, copied text and append order, empty input, pagination and the two-second duration on every page. No behavior change. |
