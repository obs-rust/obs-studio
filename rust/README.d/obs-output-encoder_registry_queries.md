# `obs-output::encoder_registry_queries`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-registry-queries.c.h` | `obs-output::encoder_registry_queries` | Registry type and caps queries preserve the existing C lookup, exact registered values, missing-ID audio/zero defaults and no mutation. Private field addresses retain the real C layout. Real-header layout checks and generated parity execute the original lookup and query bodies; unchanged Tier 2 covers both libraries. No intentional differences; Tier 4 inapplicable. |
