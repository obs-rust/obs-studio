# `obs-hotkey::object_getters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-hotkey-object-getters.c.h` | `obs-hotkey::object_getters` | Four stored fields through a private field-pointer seam: description, registerer type, registerer and pair partner ID. Exact values and pointer identity, including stored nulls; null hotkeys remain outside the C contract. No intentional differences. |
