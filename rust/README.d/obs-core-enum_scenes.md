# `obs-core::enum_scenes`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-enum-scenes.c.h` | `obs-core::enum_scenes` | Legacy main-canvas scene enumerator (#4802). Forwards the borrowed current canvas, callback identity and opaque parameter exactly once to the existing canvas enumerator, preserving traversal, stopping and ownership. Tier 1 mirrors unchanged C characterization; original-C Tier 3 checks real adapter layout, callback effects and object bytes; Tier 2 exercises both actual libraries. Uninitialized/dead core/canvas, invalid callback/parameter and overflowing references are C UB, excluded; no intentional differences. |
