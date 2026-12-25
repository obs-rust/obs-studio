# `obs-scene::kind`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-kind.c.h` | `obs-scene::kind` | Identifier-only source predicates reuse the existing exact byte comparison and guarded source identifier accessor. NULL is false; context and source type do not affect classification. Original-C parity and unchanged C characterization cover lookalikes, embedded terminators and read-only state. |
