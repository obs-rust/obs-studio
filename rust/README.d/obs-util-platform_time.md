# `obs-util::platform_time`

| C source | Rust | Notes |
|---|---|---|
| `libobs/util/platform-time.c.h` (extracted from `platform.c`) | `obs-util::platform_time` | Swapped on every OS in hybrid `libobs`. The base pair is recorded by the first call, a NULL `storage` included, as the C's `pthread_once` does, not when the library loads. The wall clock is `SystemTime::now`, which cannot fail, so the C's NULL return when `timespec_get` fails does not happen. Follows the C fix for #1505 (a result on a whole second is carried, so `tv_nsec` is always below 1000000000). `struct timespec` keeps the host `time_t` and a C `long` `tv_nsec` (32-bit on Windows). |
