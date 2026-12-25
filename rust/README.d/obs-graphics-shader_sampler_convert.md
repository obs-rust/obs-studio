# `obs-graphics::shader_sampler_convert`

| C source | Rust | Notes |
|---|---|---|
| `libobs/graphics/shader-sampler-convert.c.h` | `obs-graphics::shader_sampler_convert` | No intentional differences for defined inputs. The read-only safe core preserves defaults, ASCII state lookup and last-write precedence; the FFI adapter retains native `strtol` long-width, locale, overflow and errno semantics. |
