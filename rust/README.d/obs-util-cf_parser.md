# `obs-util::cf_parser`

| C source | Rust | Notes |
|---|---|---|
| `libobs/util/cf-parser.c.h` | `obs-util::cf_parser` | `cf_pass_pair` and `cf_adderror`, with no intentional behavior differences. Preserves token cursor position, source locations, sequential substitutions, null versus empty diagnostics, and bmalloc-owned error messages. Header-inline helpers remain C. |
