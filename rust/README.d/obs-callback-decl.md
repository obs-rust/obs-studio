# `obs-callback::decl`

| C source | Rust | Notes |
|---|---|---|
| `libobs/callback/decl.c.h` | `obs-callback::decl` | Swapped in hybrid `libobs`. `parse_decl_string` moves; `decl_param_free` and `decl_info_free` stay inline in the header. Names are `bmalloc` copies and the parameters a `bmalloc` darray. Tokens come from `obs-util::cf_tokenizer`; the parse steps are the `cf-parser.h` inlines decl.c calls, so errors, positions, and the logged warning match. The preprocessor is `obs-util::cf_preprocessor` and the two `cf-parser.c` exports are `obs-util::cf_parser`. A `#` first on a line is an error (C runs the preprocessor; `#include` reads a file). A first token that is not a name, or a function name that is not a name, fails with the C errors; C reads an uninitialized return type or calls `strcmp` on null there. A null `decl` returns false. |
