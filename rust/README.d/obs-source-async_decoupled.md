# `obs-source::async_decoupled`, `obs-source-seam`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-async-decoupled.c.h` | `obs-source::async_decoupled`, `obs-source-seam` | Unconditional flag store and enable-only locked timing invalidation plus the existing audio reset seam, including repeated enable. Unchanged actual-library characterization, safe Tier 1 mirrors and real-source Tier 3 state/order parity. No intentional differences; Tier 4 does not apply. |
