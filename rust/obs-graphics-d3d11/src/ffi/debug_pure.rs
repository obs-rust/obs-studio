//! Pure, device-free helpers of the D3D11 debug-marker exports: the
//! `D3DCOLOR` packing and the UTF-8 to fixed UTF-16 conversion, verbatim
//! from `libobs-d3d11/d3d11-subsystem.cpp.hpp:3290-3304`,
//! `libobs/util/shared/d3d9types.h:42-43` and
//! `libobs/util/platform-conversions.c.h:50-72` / `utf8-host-windows.c.h:24-44`.
//!
//! Only `core` is used here: no sibling or crate imports, no `#[no_mangle]`
//! and no `unsafe`. `rust/obs-graphics-d3d11/tests/d3d11/pure.rs` includes
//! this exact file with `#[path]` so Tier 1 tests call the production code
//! without linking the crate rlib, whose exports CGU would duplicate the
//! `obs-graphics` and `obs-c-oracle` symbols in `obs-tests-graphics`.

/// The `wchar_t wide[64]` the oracle passes to `D3DPERF_BeginEvent`
/// (`d3d11-subsystem.cpp.hpp:3295`).
pub const WIDE_LEN: usize = 64;

/// One `D3DCOLOR_ARGB` channel: `((255.0f32 * c) as i64) as u32 & 0xff`.
/// Rust's saturating float-to-int cast turns negative and NaN inputs into 0
/// and values above 1 into `0xff`, where the C++ `(DWORD)` cast is UB.
fn channel(value: f32) -> u32 {
    ((255.0f32 * value) as i64) as u32 & 0xff
}

/// `D3DCOLOR_ARGB((DWORD)(255.0f*color[3]), (DWORD)(255.0f*color[0]),
/// (DWORD)(255.0f*color[1]), (DWORD)(255.0f*color[2]))`
/// (`d3d11-subsystem.cpp.hpp:3292-3293`): alpha from `color[3]`, red from
/// `color[0]`, packed `0xAARRGGBB`.
pub fn bgra_from_color(color: [f32; 4]) -> u32 {
    (channel(color[3]) << 24)
        | (channel(color[0]) << 16)
        | (channel(color[1]) << 8)
        | channel(color[2])
}

/// Appends one scalar value, stopping at `WIDE_LEN - 1` units so the
/// trailing NUL always fits.
fn push_unit(out: &mut [u16; WIDE_LEN], len: &mut usize, unit: u16) {
    if *len < WIDE_LEN - 1 {
        out[*len] = unit;
        *len += 1;
    }
}

fn push_char(out: &mut [u16; WIDE_LEN], len: &mut usize, ch: char) {
    let mut buf = [0u16; 2];
    for unit in ch.encode_utf16(&mut buf) {
        push_unit(out, len, *unit);
    }
}

/// `os_utf8_to_wcs(text, 0, wide, 64)`: a leading UTF-8 BOM is stripped,
/// invalid sequences become U+FFFD, the result is truncated to 63 UTF-16
/// units and NUL-terminated. An empty slice (the oracle's NULL argument,
/// which leaves `wide` uninitialized and is UB) yields all zeros.
pub fn utf8_to_wide_64(bytes: &[u8]) -> [u16; WIDE_LEN] {
    let mut out = [0u16; WIDE_LEN];
    let mut len = 0usize;
    let mut rest = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    while !rest.is_empty() && len < WIDE_LEN - 1 {
        match core::str::from_utf8(rest) {
            Ok(text) => {
                for ch in text.chars() {
                    push_char(&mut out, &mut len, ch);
                }
                break;
            }
            Err(error) => {
                let valid = error.valid_up_to();
                if let Ok(text) = core::str::from_utf8(&rest[..valid]) {
                    for ch in text.chars() {
                        push_char(&mut out, &mut len, ch);
                    }
                }
                push_unit(&mut out, &mut len, 0xFFFD);
                let skip = error.error_len().unwrap_or(rest.len() - valid);
                rest = &rest[(valid + skip).min(rest.len())..];
            }
        }
    }
    out
}
