# `obs-encoder::encoder_module`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-module.c.h` | `obs-encoder::encoder_module` | #4659: borrowed encoder module identity and stored load-state queries. Reuses `obs-util::module_registry` with real-header encoder registration adapters; preserves lazy query reads, enabled-before-disabled ordering, exact ID bytes and MISSING fallback. No intentional differences on defined C inputs. |
