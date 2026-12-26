# `obs-hotkey::identity_getters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-hotkey-identity-getters.c.h` | `obs-hotkey::identity_getters` | Two public stored identity getters through a private field-pointer seam: ID and name. Exact stored IDs and name pointer identity, including stored null names; null hotkeys remain outside the C contract. No intentional differences. Real-header seam/ID layouts, differential callbacks and actual-library C characterization cover the port. |
