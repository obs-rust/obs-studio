# `obs-util::dstr`

| C source | Rust | Notes |
|---|---|---|
| `libobs/util/dstr.c` | `obs-util::dstr` | printf, wide-char and conversion functions are extracted to `util/dstr-libc.c` (ported below). Follows the C fixes for #46 (`dstr_insert_ch` overrun) and #47 (an empty `find` in `dstr_replace` is a no-op). A source that points into the destination's own buffer (`dstr_ncat` and `dstr_cat_strref` with a pointer into `dst->array`, `dstr_cat_dstr(d, d)`, `dstr_copy` from inside `dst->array`) is undefined in C: C `brealloc`s and then `memcpy`s from the freed pointer, or copies overlapping ranges. Rust finds the source again after the grow and `memmove`s it, so the result is the source bytes as they were before the call (#1297). |
