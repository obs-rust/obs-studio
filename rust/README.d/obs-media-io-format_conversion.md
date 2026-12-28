# `obs-media-io::format_conversion`

| C source | Rust | Notes |
|---|---|---|
| `libobs/media-io/format-conversion.c` | `obs-media-io::format_conversion` | No intentional differences. The C's SSE2 is integer only, so the port is scalar and parity is byte-exact. The planes are `Source`/`Sink` traits: byte slices panic where the C reads or writes out of bounds, and the shims read the caller's raw pointers at the C's offsets. `decompress_422` converted twice each row, spilling into the next, in the C too; #3031 fixed both to one row. |
