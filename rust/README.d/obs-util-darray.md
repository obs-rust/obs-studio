# `obs-util::darray`

| C source | Rust | Notes |
|---|---|---|
| `libobs/util/darray.h` (header-inline, not swapped) | `obs-util::darray` | Layout and parity only; the `struct darray` layout is the contract. `ffi::darray` works in place on a C-owned `struct darray` with bmem memory, so C and Rust can hand one array back and forth. It has the operations the output interleaver uses (#1594): insert, erase range, pop front and push back new (the function and the GCC/Clang `da_push_back_new` macro, which do the same steps), next to push back, erase and free. Keeps the C growth rule (the first allocation takes the new size, then the capacity doubles or becomes the new size) and leaves the old values in the slots past `num` after removal (characterized, not endorsed). An index or range the header asserts on panics. No intentional differences. |
