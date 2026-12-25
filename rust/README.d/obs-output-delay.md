# `obs-output::delay`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-delay.c.h` | `obs-output::delay` | Swapped in hybrid `libobs` (group `libobs.ported-output-delay`). The output is reached only through the hidden `obs_output_delay_fields()` and `obs_output_delay_signal()` (#1550); the queue is the C `struct deque` of `struct delay_data`, pushed and popped in place with `obs_util::ffi::deque`, and held packets are libobs's reference-counted copies. `delay_mutex` is taken where the C takes it. `process_delay`, `obs_output_delay_start`, `_stop` and `obs_output_cleanup_delay` are not `EXPORT` and stay hidden; `obs-output.c` installs `process_delay` as the encoder callback by name. The six "characterized, not endorsed" behaviours of `test_output_delay` are kept. Intentional difference (#7955): `reconnecting` is read with an atomic load, where the C has a plain volatile read. |
