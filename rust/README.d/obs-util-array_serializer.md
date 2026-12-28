# `obs-util::array_serializer`

| C source | Rust | Notes |
|---|---|---|
| `libobs/util/array-serializer.c` | `obs-util::array_serializer` | `get_pos` returns `bytes.num`, not `cur_pos`, as in C. `serializer.h` is header-inline (layout test only). |
