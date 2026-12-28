# `obs-output::service_context_getters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-service-context-getters.c.h` | `obs-output::service_context_getters` | Hidden borrowed name/settings getters (#4483), using real private C field addresses. No allocation, reference acquisition or mutation. Original C retained in its reference-only group; Tier 3 checks nullable field values, exact pointer identity, field addresses and unchanged service bytes. NULL services remain outside the original caller contract. |
