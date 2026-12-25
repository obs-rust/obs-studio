# `obs-hotkey::background_control`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-hotkey-background-control.c.h` | `obs-hotkey::background_control` | Retry, configure and probe requests under the existing hotkey mutex. Preserves null-core returns, repeated wakeups, callback-before-unlock, configure-failure clearing and probe cancellation/no-op behavior. Direct C characterization, safe-core tests and randomized original-C state/callback parity. No intentional differences. |
