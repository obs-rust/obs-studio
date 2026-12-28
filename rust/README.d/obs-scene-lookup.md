# `obs-scene::lookup`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-lookup.c.h` | `obs-scene::lookup` | Four exported scene lookups use a safe ordered-list core over opaque handles. Real C accessors retain video-then-audio locking and reverse unlock order, including nested group locks. Recursive lookup checks only immediate group children, preserving the original depth and first-match pointers. Direct C characterization and unchanged scene fixtures cover Tier 2; Tier 3 compares pointers, read-only item/source state and exact mutex traces with the unchanged extracted C over duplicate names/IDs, reordered lists, empty/null scenes, group guards and non-UTF-8 names. No public layouts change; Tier 4 does not apply. |
