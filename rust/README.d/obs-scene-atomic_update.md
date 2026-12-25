# `obs-scene::atomic_update`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-atomic-update.c.h` | `obs-scene::atomic_update` | Callback orchestration with a temporary strong reference and the existing C full-lock adapters. Tier 1 mirrors the unchanged C lifetime cases; Tier 3 compares ordered reference, lock, callback/data, unlock and release traces against the original body. |
