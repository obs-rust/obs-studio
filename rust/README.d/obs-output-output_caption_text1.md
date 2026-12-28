# `obs-output::output_caption_text1`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-output-caption-text1.c.h` | `obs-output::output_caption_text1` | Swapped in hybrid `libobs` (group `libobs.ported-output-caption-text1` keeps the original for the C reference). After `obs_output_valid()`'s exact NULL diagnostic, safe Rust forwards the caller's output and text pointers unchanged, NULL text included and never read, to `obs_output_output_caption_text2()` (still C) with exactly `(double)2.0f` seconds. Tier 1 mirrors the unchanged `test_output_caption_text1` on the safe core; Tier 2 runs that test's queueing cases through both libraries; Tier 3 compares the original and the shim over a recording `obs_output_output_caption_text2()` for NULL and live outputs and texts (forwarded pointers, duration bits, exact NULL log) and catches six mutants. No intentional differences; Tier 4 does not apply. |
