# `obs-source::mute_monitor_hotkeys`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-mute-monitor-hotkeys.c.h` | `obs-source::mute_monitor_hotkeys` | Four local mute/unmute and monitor-on/off callbacks use a safe generic control policy. Static C registration supplies typed getter/setter adapters over the opaque source; releases never read state and only required presses call setters. Original C bodies remain in the reference group and oracle. Tier 1 mirrors the unchanged callback matrix and routed-pair assertions; Tier 3 compares returns, reads, independent control state and setter/action effects through the Rust ABI. No public API or behavior change. |
