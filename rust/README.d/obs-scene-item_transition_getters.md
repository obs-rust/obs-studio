# `obs-scene::item_transition_getters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-item-transition-getters.c.h` | `obs-scene::item_transition_getters` | Swapped in hybrid `libobs`. Public transition pointer and duration getters preserve NULL defaults and show/hide selection, without mutation or reference acquisition. A private real-layout adapter supplies field addresses; layout and differential tests cover the unchanged C implementation. No intentional differences. |
