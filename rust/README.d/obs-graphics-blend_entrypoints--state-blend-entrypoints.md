# `obs-graphics::blend_entrypoints`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/state-blend-entrypoints.c.h` | `obs-graphics::blend_entrypoints` | Public push, pop and reset orchestration (#4296); the existing state-stack core remains unchanged. Private field adapters preserve context diagnostics; pop restores enable, separate factors, then operation. Reset retains conditional calls. Direct actual-library C characterization and original-C callback/state differential sequences cover the swap. No intentional differences. |
