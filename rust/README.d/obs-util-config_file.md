# `obs-util::config_file`

| C source | Rust | Notes |
|---|---|---|
| `libobs/util/config-file.c` | `obs-util::config_file` | Null `config`, `section` or `name` arguments are null-safe in the shim (C dereferences or stores them). Rust never re-locks the config mutex where C relies on `PTHREAD_MUTEX_RECURSIVE`. Follows the #70 save fixes (failed flush is `CONFIG_ERROR`, empty config saves). Windows non-UTF-8 paths substitute U+FFFD like libobs, via a different maximal-invalid-subpart rule. |
