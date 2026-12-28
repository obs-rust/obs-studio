# `obs-hotkey::background_error`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-hotkey-background-error.c.h` | `obs-hotkey::background_error` | Mutex-protected owned error copies, preserving NULL on failed locking or missing errors and bmalloc/bfree ownership for empty or arbitrary byte strings. Unchanged portal characterization and real-header differential parity. No intentional differences. |
