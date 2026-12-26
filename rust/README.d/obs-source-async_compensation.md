# `obs-source::async_compensation`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-async-compensation-setter.c.h`, `libobs/obs-source-async-compensation-getter.c.h` | `obs-source::async_compensation` | Public compensation request setter and getter (#5595), swapped in hybrid libobs (group `libobs.ported-source-async-compensation`). Preserves atomic stores and loads, NULL debug diagnostics (the getter answers false) and all timing/frame state without taking a mutex; NULL is rejected before the field adapter. Real-header atomic layout, original C differential sequences (each stored request read back by both getters, nothing written), unchanged audio-input resampler coverage and the unchanged `test_source_async_flag_pair` on both builds. No intentional differences. |
