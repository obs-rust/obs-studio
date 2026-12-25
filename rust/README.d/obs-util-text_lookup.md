# `obs-util::text_lookup`

| C source | Rust | Notes |
|---|---|---|
| `libobs/util/text-lookup.c` | `obs-util::text_lookup` | Rust does not crash on a value whose opening quote ends the line; C wraps the length to `SIZE_MAX`. |
