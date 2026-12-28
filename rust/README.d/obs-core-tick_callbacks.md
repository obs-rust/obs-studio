# `obs-core::tick_callbacks`, shims in `obs-core::ffi::tick_callbacks`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-core-tick-callbacks.c.h` | `obs-core::tick_callbacks`, shims in `obs-core::ffi::tick_callbacks` | Tick registration inserts at index zero without deduplication; removal erases the first matching function/parameter pair (newest duplicate). The C-owned darray and existing recursive draw_callbacks_mutex remain shared; the per-frame dispatch that consumes the array is ported separately (`libobs/obs-video-tick-callbacks.c.h` below). Safe policy tests enforce lock coverage; real-header row layout and original-C randomized operation parity cover matching, duplicates, absent removal and recursive self-removal. Unchanged transition timing coverage remains Tier 2; Tier 4 does not apply. |
