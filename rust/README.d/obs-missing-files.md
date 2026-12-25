# `obs-missing-files`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-missing-files.c.h` | `obs-missing-files` | Swapped in hybrid `libobs`. The list, each file, the path, and a source name are `bmalloc` / `bstrdup` / `bfree`, and the pointer array is the `bmalloc` darray. `add_file` does not take a reference; `append` does. `destroy` frees a file while its ref is still 1. A script or any other type stores the callback and does not call it. Append of a list to itself keeps walking as the array grows. `obs_source_get_name` and `obs_source_replace_missing_file` stay in `obs-source.c.h`. No intentional differences. |
