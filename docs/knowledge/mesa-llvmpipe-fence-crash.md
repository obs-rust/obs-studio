---
type: concept
title: "A test aborts with tpp.c:86 in Mesa's software renderer"
description: "`Fatal glibc error: tpp.c:86` in a test that draws with llvmpipe, with no libobs function in the crashing thread, is a use after free in Mesa, not in your change. Run the job again."
sources: ["#8306", "#8331", "https://gitlab.freedesktop.org/mesa/mesa/-/merge_requests/46712"]
status: active
stale_after: "CI runs a Mesa version with the fix of merge request 46712"
---

# A test aborts with `tpp.c:86` in Mesa's software renderer

## What it looks like

A test that draws, for example `test_lifecycle_stress`, aborts with signal 6:

```
Fatal glibc error: tpp.c:86 (__pthread_tpp_change_priority): assertion failed: previous_prio == -1 || ...
```

CI's Linux tests draw without a graphics card, with Mesa's llvmpipe. The crash
is rare and hits any PR.

## What to do

1. Read the stack of the crashing thread, if the log has one. In this crash it
   is a llvmpipe rasterizer thread (`lp_fence_signal`, `rasterize_scene`,
   `lp_rast.c`) without a libobs function.
2. If that fits, run the failed job again (`gh run rerun --job <id>`). Your
   change did not cause it.
3. If a libobs function is in that thread, or the message names another file
   than `tpp.c`, it is something else. Do not run it again until it is green:
   find the cause.

Do not add a retry to the test. It would also hide a real use after free in
libobs.

## Why it happens

glibc prints this when a mutex that it locks or unlocks holds garbage. A
rasterizer thread counts up a fence and then unlocks the fence's mutex.
`lp_fence_signalled()` reads the count without that mutex, so the drawing thread
can see the fence as finished and free it before the unlock is done.

Mesa has an open merge request for this, 46712. Users can only meet the bug when
OBS draws without a graphics card.

OBS warns these users in the GPU dialog and in the startup log (#8331). Once a
Mesa version has the fix, `Report::notice()` in `rust/obs-gpu-status` should
leave the warning out from that version on.
