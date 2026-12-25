# `obs-util::dstr_libc`

| C source | Rust | Notes |
|---|---|---|
| `libobs/util/dstr-libc.c.h` | `obs-util::dstr_libc` | Swapped on every OS in hybrid `libobs` (group `libobs.ported-util`). The variadic `dstr_printf`, `dstr_catf`, `dstr_vprintf` and `dstr_vcatf` stay C, copied verbatim to `util/dstr-variadic.c.h` (`libobs.rust-variadic`). Case mapping is the C library's `towupper`/`towlower` in the current locale; compares are on host `wchar_t` values, signed where it is. The conversions call the C's `os_mbs_to_utf8_ptr`/`os_utf8_to_wcs_ptr` (`platform-conversions.c`) and the ported `wchar_to_utf8`, in the C's order, so `array`, `len` and `capacity` match. Kept, characterized, not endorsed: `dstr_to_mbs` converts with `os_mbs_to_utf8_ptr`. No intentional differences (#1855). |
