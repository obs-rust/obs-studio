# `obs-core::video_scale_effects`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-video-scale-effects.c.h` | `obs-core::video_scale_effects` | Private dispatch for the five loaded bits and exact borrowed effect identity, including NULL selections and unknown-selector default. C owns private layout through a five-pointer output array; no struct layout is mirrored. Original static helpers remain in the C-reference group and oracle. Tier 1 mirrors the unchanged C characterization; The C contract exercises the verbatim `get_scale_effect()` caller through Rust in the category binary; installed hybrid/reference library and symbol parity remain Tier 2 landing checks; Tier 3 compares pointers and unchanged real-header state. No intentional differences; Tier 4 inapplicable. |
