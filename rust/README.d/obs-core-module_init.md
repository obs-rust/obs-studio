# `obs-core::module_init`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-module-init.c.h` | `obs-core::module_init` | Safe lifecycle ordering preserves NULL/core and loaded shortcuts, callback ownership through loadingModule, result storage, failure retry, exact warning and profile arguments. Opaque live C adapters avoid private Rust layouts and support standalone Rust-static consumers. Tier 1 and real-header Tier 3 trace parity cover callback and diagnostic state. No intended differences; Tier 4 inapplicable. |
