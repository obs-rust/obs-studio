# `obs-util::path_extension`

| C source | Rust | Notes |
|---|---|---|
| `libobs/util/path-extension.c` (extracted from `platform.c`) | `obs-util::path_extension` | NULL `path` returns NULL in Rust (C dereferences it). |
