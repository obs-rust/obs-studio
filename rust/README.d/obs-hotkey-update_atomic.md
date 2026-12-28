# `obs-hotkey::update_atomic`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-hotkey-update-atomic.c.h` | `obs-hotkey::update_atomic` | Synchronous callback under the existing recursive registry mutex; failed locking is a no-op. Exact callback data identity, nested updates, and lock/callback/unlock trace parity against the original C. No intentional differences. |
