# `obs-util::profiler`

| C source | Rust | Notes |
|---|---|---|
| `libobs/util/profiler.c` | `obs-util::profiler` | Names are pointer identity. Print and the CSV/gzip dump are `obs-util::profiler_io` (`util/profiler-io.c`). `profile_store_name` stays in `util/profiler-variadic.c` and pushes through hidden `profiler_name_store_push`. The root mutex is process-lifetime, so `profiler_free` does not make a later `profiler_start` undefined. Tier 3 feeds both sides one scripted `os_gettime_ns`, so the time buckets match that clock. |
