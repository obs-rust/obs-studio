# `obs-hotkey::background_press`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-hotkey-background-press.c.h` | `obs-hotkey::background_press` | Inverted disable bit stored under the existing hotkey seam lock; exact synchronous `hotkey_background_press_changed(bool enabled)` signal after unlock, once per transition. Preserves missing-core no-op, repeated-value silence, fixed 128-byte calldata and listener re-entry. Unchanged C characterization, safe-core mirrors and original-C differential state/payload/lock parity. No intentional differences. |
