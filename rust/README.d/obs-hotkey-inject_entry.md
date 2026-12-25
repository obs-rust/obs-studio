# `obs-hotkey::inject_entry`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-hotkey-inject-entry.c.h` | `obs-hotkey::inject_entry` | Captures one injection event after the existing hotkey seam locks, forwards every binding in the existing C array walk, including false events, then unlocks. Preserves all modifier bits and one captured strict flag through callbacks and live registry mutation. Unchanged C recorder, safe mirrors, real-header layout and original-C differential parity. No intentional differences. |
