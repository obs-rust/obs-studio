# `obs-util::cf_preprocessor`

| C source | Rust | Notes |
|---|---|---|
| `libobs/util/cf-lexer.c` (the preprocessor) | `obs-util::cf_preprocessor` | Swapped in hybrid `libobs` (group `libobs.ported-util`); the file's tokenizer and parser rows are below. All five exports move, and `#include` reads its files through the `IncludeFiles` trait (`os_fopen` plus `os_fread_utf8` in C). The `#include`d files become C lexers of their own, through `cf_lexer_lex`, in the order C pushes them (a file after the files it included), so the effect and shader parsers walk the same `pp->tokens`. An error on a token of an `#include`d file is reported at its position in its own file, where C subtracts the pointer from the main lexer's text. A cycle of define values stops after 32 levels; C recurses until its stack overflows. Reads NUL for the end-of-stream marker; C reads its null string's first byte. |
