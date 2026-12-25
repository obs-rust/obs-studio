# `obs-hotkey::unregister`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-hotkey-unregister.c.h` | `obs-hotkey::unregister` | Ordered hash removal, unregister notification, weak-owner release and clearing, binding removal and destruction. Preserves the source-specific extra null release and missing/future-ID no-ops. Private storage adapters retain C layouts. Existing public C characterization runs against both libraries; safe Rust characterization and randomized original-C differential traces cover owner categories and removal sequences. No intentional differences. |
