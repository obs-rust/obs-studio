# `obs-util::profiler_io`

| C source | Rust | Notes |
|---|---|---|
| `libobs/util/profiler-io.c` (extracted from `profiler.c`) | `obs-util::profiler_io` | `profiler_print`, `profiler_print_time_between_calls`, `profiler_snapshot_dump_csv` and `_csv_gz`; `profile_print_func` (not `EXPORT`) is a hidden shim. `%g` and `%p` are the C runtime's `snprintf`, so the text is byte-identical. gzip is `flate2` (miniz_oxide), not zlib: the compressed bytes and the header's OS byte differ, the CSV inside is identical. A NULL `snap` to the CSV dumps writes the header alone, and a NULL file name returns false (C dereferences both); an entry with a NULL name prints an empty name (C passes NULL to `%s`). An expected time above `u64::MAX / 1.02` saturates the ±2% bound, where the C conversion is undefined. |
