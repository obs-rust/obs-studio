# `obs-source::module_lookup`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-module.c.h` | `obs-source::module_lookup` | #4639: borrowed module identity and load-state queries. Shared `obs-util::module_registry` searches enabled then disabled lists with a type-specific ID adapter for future output/encoder ports; source-only NULL and scene/group rules stay in obs-source. Private layout remains behind real-header adapters. No intentional behavior differences on defined C inputs. |
