# `obs-util::util_uint64`

| C source | Rust | Notes |
|---|---|---|
| `libobs/util/util_uint64.h` (header-inline, not swapped) | `obs-util::util_uint64` | No intentional differences. Like the header, `mul_div64` does exact 128-bit math on MSVC x64 and `(num / div) * mul + (rem * mul) / div` in wrapping u64 elsewhere, so the two differ once `rem * mul` overflows. Panics where the C is UB or faults: `div == 0`, and on MSVC x64 a quotient past 64 bits; parity excludes those. |
