# `obs-output::output_last_error`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-set-last-error.c.h` | `obs-output::output_last_error` | Public error setter with a private writable-slot adapter. Preserves NULL diagnostics, replacement/clearing and empty or arbitrary-byte strings using libobs allocator ownership. Tier 1 mirrors existing C characterization; Tier 3 compares replacement sequences and untouched output state. Aliasing the old allocation is excluded as undefined in C. |
