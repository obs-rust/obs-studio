# `obs-source::hidden_setter`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-hidden-setter.c.h` | `obs-source::hidden_setter` | Hidden-state assignment through a borrowed boolean and thin ABI shim; real private field adapter, full-object C oracle parity, repeated assignments and unchanged `test_source_boolean_queries` coverage. NULL is checked before any field accessor; excluded from C differential inputs. |
