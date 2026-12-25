# `obs-hotkey::background_app_id`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-hotkey-background-app-id.c.h` | `obs-hotkey::background_app_id` | Synchronized borrowed background application ID: failed lock returns null, successful lock reads the exact stored pointer and unlocks once. Actual-library lifecycle characterization, real-header field-pointer layout, and differential synchronization parity. The standalone portal test supplies live adapters. No intentional differences. |
