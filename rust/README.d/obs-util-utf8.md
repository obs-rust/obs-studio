# `obs-util::utf8`

| C source | Rust | Notes |
|---|---|---|
| `libobs/util/utf8.c` | `obs-util::utf8` | Swapped on every OS. The Windows branch (`platform::windows::utf8`) calls `MultiByteToWideChar`/`WideCharToMultiByte` with the C's arguments; sizes above `i32::MAX` give 0 instead of a negative `int`. Shims are hidden like the C original (not exported by libobs). |
