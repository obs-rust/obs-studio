# `obs-output::encoder_settings`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-settings.c.h` | `obs-output::encoder_settings` | Stored settings pointer with exactly one owned reference; NULL encoder diagnostic and unchanged private state. Safe core, thin opaque-pointer accessor, original-C differential ownership/lifetime coverage and unchanged encoder characterization. No intentional differences. |
