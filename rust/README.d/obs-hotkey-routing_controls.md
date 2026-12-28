# `obs-hotkey::routing_controls`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-hotkey-routing-controls.c.h` | `obs-hotkey::routing_controls` | Callback router/context replacement and rerouting flag storage under the existing recursive registry lock. Failed locking is a no-op; null routers and opaque context pointer identity are preserved. No intentional differences. Tier 3 uses the original C and real-header field adapter; unchanged `test_hotkey_press_state` covers routed dispatch through both libraries. |
