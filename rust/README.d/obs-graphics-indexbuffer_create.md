# `obs-graphics::indexbuffer_create`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/indexbuffer-create.c.h` | `obs-graphics::indexbuffer_create` | Swapped in hybrid `libobs` (group `libobs.ported-indexbuffer-create`). `gs_indexbuffer_create()` preserves context validation, null/zero dispatch, exact `GS_DUP_BUFFER` sizing with libobs `bmemdup`, and device ownership including failure. A private C adapter owns context/device layout and dispatch; the safe Rust core owns duplication decisions. Tier 1 mirrors the unchanged prerequisite `test_indexbuffer_create` in the Graphics category; Tier 3 compares the extracted C and Rust bridge over the real private header, bounded random bytes, pointer identity, independent copies, flags, returns and exact missing-context logs. No intentional behavior differences; Tier 4 does not apply. |
