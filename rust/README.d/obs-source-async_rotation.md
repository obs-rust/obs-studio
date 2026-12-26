# `obs-source::async_rotation`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-async-rotation.c.h` | `obs-source::async_rotation` | Signed rotations normalize to 0–359 without overflow, including LONG_MIN. The public setter preserves NULL as a no-op and updates only the private rotation field through a C address adapter. Unchanged C characterization and randomized C-oracle sequence parity cover the swap; no intentional differences. |
