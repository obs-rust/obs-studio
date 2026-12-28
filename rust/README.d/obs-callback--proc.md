# `obs-callback`

| C source | Rust | Notes |
|---|---|---|
| `libobs/callback/proc.c.h` | `obs-callback` | Swapped in hybrid `libobs`. The four `proc_handler_*` exports move. The handler is a `Box`. Declaration strings stay `bmalloc` / `bfree`, and `bnum_allocs` still balances across create and destroy. `parse_decl_string` is the `obs-callback::decl` port. A null handler returns without allocating. A null procedure name on an empty handler returns false. Once a proc is registered, the shim faults in `strcmp`. A null callback is stored and faults if called. The duplicate-name warning is logged after the table lock is released. `pthread_mutex_init_recursive` failure is not reproduced. |
