# `obs-hotkey::background_enum`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-hotkey-background-enum.c.h` | `obs-hotkey::background_enum` | Public background shortcut enumeration under the hotkey mutex: a NULL callback returns before locking, an unavailable core returns without calls, the live list (count and entries) is read again before every callback, arguments are the exact combination, borrowed trigger and bound flag with the caller's data, a false return stops early, and every acquired lock is released once. The unchanged isolated C characterization stays; an actual-library lifecycle test reaches the exported symbol. Real-header shortcut layout, borrowed list-pointer check and differential parity over the original C. No intentional differences. |
