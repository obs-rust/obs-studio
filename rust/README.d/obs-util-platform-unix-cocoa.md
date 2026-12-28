# `obs-util::platform::unix::cocoa`

| C source | Rust | Notes |
|---|---|---|
| `libobs/util/platform-cocoa.m` | `obs-util::platform::unix::cocoa` | Swapped on macOS in hybrid `libobs`. `os_cpu_usage_info` and `os_inhibit_t` are `Box` values. Core-count and total-memory caches take a mutex. A null `os_get_proc_memory_usage` returns false. A null `cfstr_copy_dstr` dstr pointer returns false. The `cfstr_copy_dstr` slow path zeros the gap past the first NUL, and the `cfstr_copy_cstr` slow path is sized to the C string. An empty inhibit reason is `CFStringCreateWithCString("")`. A null `UTF8String` becomes an empty base path. |
