# `obs-scene::group_resize_defer`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-item-group-resize-defer.c.h` | `obs-scene::group_resize_defer` | Atomic begin/end preserve nesting and unmatched-end underflow. Only an end whose decrement returns zero schedules a resize; neither entry point takes the scene mutex, emits signals or runs transforms. The existing update walk consumes the flag later. Native C field operations retain platform long widths and atomic ordering; no item layout is mirrored. NULL diagnostics and bounded operation sequences compare every real-header item byte against the unchanged C reference. |
