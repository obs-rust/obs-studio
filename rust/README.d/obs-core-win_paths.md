# `obs-core::win_paths`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-windows-paths.c.h` | `obs-core::win_paths` | The Windows hybrid build uses Rust for `get_module_extension` and `find_libobs_data_file`. The C reference keeps the original functions in `libobs.ported-windows-paths`. Both hooks are private. |

Windows modules use the static suffix `.dll`. Built-in data lookup appends the name to `../../data/libobs/` as given. Only a miss tries the same prefix relative to the executable. A hit returns a caller-owned copy of the exact path that was probed. A miss returns NULL so `obs_find_data_file` can try user-added paths.

No intentional differences from C. The Windows parity tests compare the real host calls and force first hits, fallback hits and misses in the original C and Rust searches. They also compare the probe counts and returned bytes, including empty names and names that are not UTF-8.
