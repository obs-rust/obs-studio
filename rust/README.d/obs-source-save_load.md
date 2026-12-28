# `obs-source::save_load`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-save-load.c.h` | `obs-source::save_load` | Source save/load callback and signal ordering, invalid plugin-data guards and parent-first reverse direct-filter traversal (#4353). Private live adapter preserves callbacks, settings identity and existing signal privacy. Tier 1 mirrors the C characterization; Tier 3 exercises actual exports against original C. No intentional differences; Tier 4 does not apply. |
