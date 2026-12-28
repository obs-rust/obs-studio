# `obs-output::output_caption_queue`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-caption-queue.c.h` | `obs-output::output_caption_queue` | Copies each CEA-708 triplet to every configured track in slot order under that track’s real caption mutex. Preserves sparse tracks, zero packets, repeated append order, C deque ownership and independent input copies. Direct C characterization, safe-core tests, real public-caption layout checks and differential batches cover the swap. No intentional differences. |
