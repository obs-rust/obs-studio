# `obs-graphics::effect_parser_lifecycle`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/effect-parser-lifecycle.c.h` | `obs-graphics::effect_parser_lifecycle` | No intentional differences. Hidden `ep_free` cleanup order and traversal are Rust; existing header-inline element and cf-parser destructors remain C through private adapters. Borrowed effect/dependency/property pointers and unused top-level files/tokens are preserved. |
