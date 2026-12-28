# `obs-callback`

| C source | Rust | Notes |
|---|---|---|
| `libobs/callback/calldata.c.h` | `obs-callback` | Swapped in hybrid `libobs`. Only `calldata_get_data`, `calldata_set_data`, and `calldata_get_string` move. The header inlines stay, including create, destroy, clear, and free. A non-fixed stack is still `bmalloc` / `brealloc` / `bfree`. A null `out`, a null string out-pointer, or a null stack with a non-zero size returns false; C would read or write through the null. A walk past the used size is not found. Well-formed stacks match, including the exact-fit grow. |
