# `obs-core::win_system_log`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-windows-system-log.c.h` | `obs-core::win_system_log`, `obs-core::ffi::win_system_log` | The hybrid Windows build calls Rust through the private `log_system_info` entry. The C reference keeps the original in the `libobs.ported-windows-system-log` group. |

The startup log reads the version for the gaming feature gate, then logs processor details, core counts, memory, Windows version, emulation, administrator status, gaming settings, security products and conflicting software in order. The five settings use the existing `win_system_info` rules. A failed Game Mode read retries the old value name. A successful zero means Off. The build and version used for these decisions live on the stack.

The Windows host takes both memory figures from one snapshot. The four probes in `obs-windows.c.h` still handle CPU registry strings, the administrator token, Security Center COM objects and the Lenovo Vantage service. No intentional differences for defined inputs. On a failed `GlobalMemoryStatusEx` the original reads uninitialized fields. Rust uses zero for both figures.

`test_windows_system_log` captures the real `obs_startup` log. The Windows Tier 3 test compares log levels, format strings, rendered lines and probe order against the C reference for successful memory snapshots, including all combinations of missing gaming values around build 19042. The portable unit tests check registry keys and read order.
