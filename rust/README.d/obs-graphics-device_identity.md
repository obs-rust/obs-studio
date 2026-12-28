# `obs-graphics::device_identity`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/graphics-device-identity.c.h` | `obs-graphics::device_identity` | Swapped in hybrid `libobs` (Refs #5387; prerequisite #5385). Safe Rust admits the context before real private dispatch, preserves mandatory callbacks, exact debug messages and borrowed object/name pointers, including NULL devices and results. Existing demand-linked device-query support reaches every standalone Rust-static consumer. Tier 1 mirrors the unchanged C characterization; Tier 3 checks original-C pointer/callback/device/diagnostic traces. No intentional differences; Tier 4 does not apply. |
