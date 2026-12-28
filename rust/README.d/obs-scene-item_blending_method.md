# `obs-scene::item_blending_method`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-item-blending-method.c.h` | `obs-scene::item_blending_method` | Stores nonnegative enum values verbatim, preserving NULL diagnostics and every surrounding item byte, including transform dirtiness. Private C field access follows Rust NULL validation; callback-only exact differential parity covers repeated writes. No intentional differences. |
