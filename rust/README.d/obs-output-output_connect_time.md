# `obs-output::output_connect_time`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-connect-time.c.h` | `obs-output::output_connect_time` | Callback query through a private by-value callback/data seam. Preserves the NULL diagnostic, missing callback -1, exact signed result, callback data identity (including stored NULL), one invocation and silent valid outputs. Real-header layout, unchanged C characterization and exact differential coverage; no intentional differences. |
