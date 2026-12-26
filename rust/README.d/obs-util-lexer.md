# `obs-util::lexer`

| C source | Rust | Notes |
|---|---|---|
| `libobs/util/lexer.c` | `obs-util::lexer` | Header-inline helpers stay C; the two `cf-parser.c` exports and the `cf-lexer.c` preprocessor are ported separately. Follows the C fix for #48 (an empty strref sorts before a non-empty one in both argument orders). |
