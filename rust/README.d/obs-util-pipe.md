# `obs-util::pipe`

| C source | Rust | Notes |
|---|---|---|
| `libobs/util/pipe.c`, `pipe-posix.c`, `pipe-windows.c` | `obs-util::pipe` | Swapped on every OS. Null command, args or arg are null-safe in the shim (C would crash). A signaled child returns its pid from `os_process_pipe_destroy`, as in C. On Windows, Win32 is called as in C (not `std::process`), and handles C leaks when creating a pipe fails half-way are closed. |
