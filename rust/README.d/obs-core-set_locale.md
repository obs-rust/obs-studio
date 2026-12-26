# `obs-core::set_locale`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-set-locale.c.h` | `obs-core::set_locale` | Locale replacement and ordered module notifications through private field adapters. Frees old bmem storage before copying, stores the owned copy before callbacks, forwards the original pointer including NULL, and reads each next link after dispatch. Safe Tier 1 mirrors unchanged `test_set_locale`; Tier 3 compares the original C with the actual Rust FFI over bounded locale/list cases, including callback-time link changes. The common reference-only group covers every host; the native test fixture manifest remains unchanged. No intentional behavior differences; Tier 4 does not apply. |
