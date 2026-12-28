# `obs-source::update_properties`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-update-properties.c.h` | `obs-source::update_properties` | Swapped in hybrid libobs. Validate before one synchronous source-only notification with the exact source pointer, including private sources and repeated calls. C-owned validation and signal adapters preserve the NULL diagnostic and settings. The unchanged `test_source_update_properties` runs OFF/ON; original-C parity also covers calldata mutation and reentrancy. No intentional differences. |
