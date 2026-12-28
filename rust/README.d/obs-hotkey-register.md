# `obs-hotkey::register`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-hotkey-register.c.h` | `obs-hotkey::register` | Five single-hotkey registration wrappers; preserves NULL/private-owner admission, absent-core results, weak owner/context identity, callback/data forwarding and lock order. Allocation, saved bindings, signals and teardown remain in the C engine. Unchanged C characterization and randomized oracle parity; no intentional differences. |
