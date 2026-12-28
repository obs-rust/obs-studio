# `obs-audio-monitoring::pulse_stream_flags`

| C source | Rust | Notes |
|---|---|---|
| `libobs/audio-monitoring/pulse/pulseaudio-stream-flags.c.h` | `obs-audio-monitoring::pulse_stream_flags` | Swapped in hybrid `libobs` on Linux and FreeBSD with `ENABLE_PULSEAUDIO` (group `libobs.ported-pulse`); `pulseaudio-output.c` calls the three functions inside libobs. The C file has no `EXPORT`, so the shims stay hidden. They are built on every host and unused where PulseAudio monitoring is not. The `<pulse/def.h>` values are Rust constants, compared against libpulse's header by the parity test where it is installed (the oracle's stand-in header defines them elsewhere). The `uint64_t` arithmetic wraps as in C. A null `backlog` returns 0 (C dereferences it). `test_pulse_monitor_flags` and `test_pulse_monitor_backlog` compile the C into themselves, so only Tier 3 compares the swap. |
