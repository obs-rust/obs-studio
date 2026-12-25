# `obs-scene::create`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-create.c.h` | `obs-scene::create` | Public/private scene constructors route unchanged names and the literal scene ID through real private C source-factory adapters on the borrowed main canvas. C retains settings, signals, visibility and ownership; the returned context-data identity is unchanged. No intentional differences. |
