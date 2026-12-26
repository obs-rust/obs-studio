# `obs-output::caption_text`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-caption-text.c.h` | `obs-output::caption_text` | Swapped in hybrid `libobs` (group `libobs.ported-output-caption-text`). A pure function: `obs_output_caption_text_page`, declared in `obs-internal.h` without `EXPORT` and hidden, takes the cursor into the caption text and the caller's page buffer, as the C does; `obs_output_output_caption_text2()` (still C) calls it once per page and queues the pages. The safe core works on a `&[u8]` and cannot panic, index out of bounds or overflow (untrusted text from obs-websocket `SendStreamCaption`). The shim gives it a window of the string, doubled while the page reads the window's end, so a call reads about what the C reads, never the whole rest of the text. The five "characterized, not endorsed" behaviours of `test_output_caption_text` are kept. No intentional differences. |
