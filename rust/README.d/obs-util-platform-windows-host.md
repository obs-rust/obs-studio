# `obs-util::platform::windows::host`

| C source | Rust | Notes |
|---|---|---|
| `libobs/util/platform-windows.c` | `obs-util::platform::windows::host` | Swapped on Windows in hybrid `libobs`. `os_dir`, `os_cpu_usage_info`, and `os_inhibit_t` are `Box` values, freed by the close and destroy shims. Returned path strings are `bmalloc`. A null `os_glob` out-pointer returns -1 and writes nothing. Null `os_dlsym`, `os_dlclose`, `os_readdir`, and `os_closedir` do not crash. Version, core-count, and total-memory caches take a mutex; the stored values match the C statics. `DllMain` sets the timer period only. libobs does not define `PTW32_STATIC_LIB`, so the pthread static-lib hooks stay out. A short plugin image is caught with MSVC `__try` in `plugin_seh.c`; MinGW runs the same checks without that handler. `get_win_release_id` and `DllMain` stay hidden. |
