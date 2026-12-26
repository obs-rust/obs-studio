# `obs-util::platform::unix::nix`

| C source | Rust | Notes |
|---|---|---|
| `libobs/util/platform-nix.c` | `obs-util::platform::unix::nix` | Swapped on macOS, Linux, and FreeBSD. The Apple clock, paths, CPU, memory, and inhibit live in the Cocoa platform module. `os_inhibit_sleep_*` on Linux and FreeBSD is `util/platform-nix-inhibit.c`, the next row. `os_opendir` copies the path (C keeps the caller's pointer). Null pointers that would crash return an error or null. Glob paths are copies freed by `os_globfree`. `os_dir` and `os_cpu_usage_info` are `Box` values, not `bmalloc`. Core-count and total-memory caches take a mutex. A missing `$HOME` still `bcrash`es in the shim. FreeBSD total memory reads `hw.physmem`. |
