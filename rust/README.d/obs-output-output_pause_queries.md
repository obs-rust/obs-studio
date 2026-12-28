# `obs-output::output_pause_queries`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-pause-queries.c.h` | `obs-output::output_pause_queries` | Public paused flag and pause-offset queries (#4054), preserving the atomic load, pause mutex, null diagnostics and full-width timestamps. Real-header layout, deterministic read-under-lock probe, differential mutation coverage and unchanged actual-library Tier 2. No intentional differences; Tier 4 does not apply. |
