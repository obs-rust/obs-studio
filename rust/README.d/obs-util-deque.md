# `obs-util::deque`

| C source | Rust | Notes |
|---|---|---|
| `libobs/util/deque.h` (header-inline, not swapped) | `obs-util::deque` | Layout and parity only; the `struct deque` layout is the contract. `ffi::deque` runs the safe core in place on a C-owned `struct deque` with bmem memory, so C's `deque_free` frees what Rust allocated. Keeps the C growth rule (the first push allocates its size, then the capacity doubles or becomes the new size) and `end_pos == capacity` when full and unwrapped. A null pop destination is `discard_front` / `discard_back` in the safe API. No intentional differences. |
