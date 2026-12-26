# `obs-core::canvas_remove`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-canvas-remove.c.h` | `obs-core::canvas_remove` | #5704: removal orchestration uses existing canvas rules and real retain/release/signal APIs. Reads flags before promotion, then rereads the promoted canvas, writes REMOVED before global/local callbacks, and releases once. Main/already-removed canvases and failed promotions are no-ops. One private C flags setter; no ABI structs or intentional differences. Tier 1 mirrors the unchanged lifecycle fixture; Tier 3 compares original C and the Rust shim with real references, handlers, callback flag mutations and repeated calls. NULL canvases and invalid controls retain the original undefined-input exclusion. Tier 4 inapplicable. |
