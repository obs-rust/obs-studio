//! Tier 1: the AVX2 decompress row kernels against the scalar row bodies
//! (#3206).
//!
//! Each kernel converts eight pixels (four chroma pairs) per AVX2 iteration
//! and finishes the tail scalar, so the cases below run every width from one
//! full vector through a partial second one. The output is pinned to the
//! scalar bytes, and one full-vector case per conversion is pinned to
//! literals. The kernels are `#[target_feature(enable = "avx2")]` and
//! unsafe, so a host without AVX2 skips them; the public conversions run on
//! every host through `format_conversion` and `format_conversion_parity`.

#![cfg(any(
    target_arch = "x86_64",
    all(target_arch = "aarch64", target_endian = "little")
))]

use crate::format_conversion::{
    decompress_420_row_scalar, decompress_422_row_scalar, decompress_nv12_row_scalar,
};

const CANARY: u8 = 0xA5;

/// `len` deterministic bytes from `seed` (an LCG).
fn row(len: usize, seed: u32) -> Vec<u8> {
    let mut state = seed.wrapping_mul(2_654_435_761).wrapping_add(1);
    (0..len)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 24) as u8
        })
        .collect()
}

/// `u` and `v` interleaved as NV12 stores them.
fn nv12_chroma(u_row: &[u8], v_row: &[u8]) -> Vec<u8> {
    u_row
        .iter()
        .zip(v_row)
        .flat_map(|(&u, &v)| [u, v])
        .collect()
}

#[cfg(target_arch = "x86_64")]
#[test]
#[allow(unsafe_code)] // the AVX2 kernels are `unsafe fn` for their row slices
fn avx2_decompress_rows_match_scalar() {
    if !std::arch::is_x86_feature_detected!("avx2") {
        return;
    }
    // One full vector (four pairs), then every tail length up to a second
    // full vector.
    for width_d2 in 4..=17 {
        let luma = row(width_d2 * 2, 1);
        let u_row = row(width_d2, 2);
        let v_row = row(width_d2, 3);
        let uv_row = nv12_chroma(&u_row, &v_row);

        let mut want = vec![CANARY; width_d2 * 8];
        decompress_420_row_scalar(&luma, &u_row, &v_row, &mut want, width_d2);
        let mut got = vec![CANARY; width_d2 * 8];
        // SAFETY: the CPU has AVX2 and every row covers the bytes the
        // kernel reads and writes for `width_d2` pairs.
        unsafe {
            crate::platform::format_conversion_avx2::decompress_420_row(
                &luma, &u_row, &v_row, &mut got, width_d2,
            );
        }
        assert_eq!(got, want, "I420, {width_d2} pairs");

        let luma1 = row(width_d2 * 2, 5);
        let mut want0 = vec![CANARY; width_d2 * 8];
        let mut want1 = vec![CANARY; width_d2 * 8];
        decompress_nv12_row_scalar(&luma, &uv_row, &mut want0, width_d2);
        decompress_nv12_row_scalar(&luma1, &uv_row, &mut want1, width_d2);
        let mut got0 = vec![CANARY; width_d2 * 8];
        let mut got1 = vec![CANARY; width_d2 * 8];
        // SAFETY: as above; both rows cover `width_d2` pairs.
        unsafe {
            crate::platform::format_conversion_avx2::decompress_nv12_row_pair(
                &luma, &luma1, &uv_row, &mut got0, &mut got1, width_d2,
            );
        }
        assert_eq!(got0, want0, "NV12 row pair first row, {width_d2} pairs");
        assert_eq!(got1, want1, "NV12 row pair second row, {width_d2} pairs");

        let input = row(width_d2 * 4, 4);
        for leading_lum in [false, true] {
            let mut want = vec![CANARY; width_d2 * 8];
            decompress_422_row_scalar(&input, &mut want, width_d2, leading_lum);
            let mut got = vec![CANARY; width_d2 * 8];
            // SAFETY: as above; `input` holds `4 * width_d2` bytes.
            unsafe {
                crate::platform::format_conversion_avx2::decompress_422_row(
                    &input,
                    &mut got,
                    width_d2,
                    leading_lum,
                );
            }
            assert_eq!(
                got, want,
                "4:2:2 (leading_lum {leading_lum}), {width_d2} words"
            );
        }
    }
}

/// One full AVX2 vector: four chroma pairs, eight pixels.
#[cfg(target_arch = "x86_64")]
#[test]
#[allow(unsafe_code)] // as above
fn avx2_decompress_rows_match_pinned_bytes() {
    if !std::arch::is_x86_feature_detected!("avx2") {
        return;
    }
    const PAIRS: usize = 4;
    let luma = [0x01u8, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08];
    let u_row = [0x10u8, 0x20, 0x30, 0x40];
    let v_row = [0x11u8, 0x21, 0x31, 0x41];

    // `luma << 16 | u << 8 | v` per pixel, little-endian.
    let i420: [u8; 32] = [
        0x11, 0x10, 0x01, 0x00, 0x11, 0x10, 0x02, 0x00, 0x21, 0x20, 0x03, 0x00, 0x21, 0x20, 0x04,
        0x00, 0x31, 0x30, 0x05, 0x00, 0x31, 0x30, 0x06, 0x00, 0x41, 0x40, 0x07, 0x00, 0x41, 0x40,
        0x08, 0x00,
    ];
    let mut out = vec![CANARY; PAIRS * 8];
    // SAFETY: the CPU has AVX2 and each row covers four pairs.
    unsafe {
        crate::platform::format_conversion_avx2::decompress_420_row(
            &luma, &u_row, &v_row, &mut out, PAIRS,
        );
    }
    assert_eq!(out, i420);

    // `luma | uv << 8`, `uv` the native-endian `u16` pair.
    let uv_row = nv12_chroma(&u_row, &v_row);
    let nv12: [u8; 32] = [
        0x01, 0x10, 0x11, 0x00, 0x02, 0x10, 0x11, 0x00, 0x03, 0x20, 0x21, 0x00, 0x04, 0x20, 0x21,
        0x00, 0x05, 0x30, 0x31, 0x00, 0x06, 0x30, 0x31, 0x00, 0x07, 0x40, 0x41, 0x00, 0x08, 0x40,
        0x41, 0x00,
    ];
    let luma1 = [0x09u8, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x10];
    let mut out0 = vec![CANARY; PAIRS * 8];
    let mut out1 = vec![CANARY; PAIRS * 8];
    // SAFETY: as above.
    unsafe {
        crate::platform::format_conversion_avx2::decompress_nv12_row_pair(
            &luma, &luma1, &uv_row, &mut out0, &mut out1, PAIRS,
        );
    }
    assert_eq!(out0, nv12);
    let nv12_1: [u8; 32] = [
        0x09, 0x10, 0x11, 0x00, 0x0a, 0x10, 0x11, 0x00, 0x0b, 0x20, 0x21, 0x00, 0x0c, 0x20, 0x21,
        0x00, 0x0d, 0x30, 0x31, 0x00, 0x0e, 0x30, 0x31, 0x00, 0x0f, 0x40, 0x41, 0x00, 0x10, 0x40,
        0x41, 0x00,
    ];
    assert_eq!(out1, nv12_1);

    // Each input word, then its duplicate with the other luma byte: YUY2
    // `[Y0, U, Y1, V]` takes `Y1` into the first byte, UYVY
    // `[U, Y0, V, Y1]` takes it into the second.
    let input = [0xAAu8, 0xBB, 0xCC, 0xDD];
    let yuy2: [u8; 8] = [0xAA, 0xBB, 0xCC, 0xDD, 0xCC, 0xBB, 0xCC, 0xDD];
    let uyvy: [u8; 8] = [0xAA, 0xBB, 0xCC, 0xDD, 0xAA, 0xDD, 0xCC, 0xDD];
    let mut out = vec![CANARY; 8];
    // SAFETY: as above; one input word.
    unsafe {
        crate::platform::format_conversion_avx2::decompress_422_row(&input, &mut out, 1, true);
    }
    assert_eq!(out, yuy2);
    let mut out = vec![CANARY; 8];
    // SAFETY: as above.
    unsafe {
        crate::platform::format_conversion_avx2::decompress_422_row(&input, &mut out, 1, false);
    }
    assert_eq!(out, uyvy);
}

#[cfg(all(target_arch = "aarch64", target_endian = "little"))]
#[test]
#[allow(unsafe_code)] // the NEON kernels are `unsafe fn` for their row slices
fn neon_decompress_rows_match_scalar() {
    // Cover below one vector, exact vectors (8 pairs / 4 words), and tails.
    for width_d2 in 1..=25 {
        let luma = row(width_d2 * 2, 1);
        let u_row = row(width_d2, 2);
        let v_row = row(width_d2, 3);
        let uv_row = nv12_chroma(&u_row, &v_row);

        let mut want = vec![CANARY; width_d2 * 8];
        decompress_420_row_scalar(&luma, &u_row, &v_row, &mut want, width_d2);
        let mut got = vec![CANARY; width_d2 * 8];
        // SAFETY: NEON is baseline on AArch64 and every row covers `width_d2` pairs.
        unsafe {
            crate::platform::format_conversion_neon::decompress_420_row(
                &luma, &u_row, &v_row, &mut got, width_d2,
            );
        }
        assert_eq!(got, want, "NEON I420, {width_d2} pairs");

        let mut want = vec![CANARY; width_d2 * 8];
        decompress_nv12_row_scalar(&luma, &uv_row, &mut want, width_d2);
        let mut got = vec![CANARY; width_d2 * 8];
        // SAFETY: as above.
        unsafe {
            crate::platform::format_conversion_neon::decompress_nv12_row(
                &luma, &uv_row, &mut got, width_d2,
            );
        }
        assert_eq!(got, want, "NEON NV12, {width_d2} pairs");

        let luma1 = row(width_d2 * 2, 5);
        let mut want1 = vec![CANARY; width_d2 * 8];
        decompress_nv12_row_scalar(&luma1, &uv_row, &mut want1, width_d2);
        let (mut got0, mut got1) = (vec![CANARY; width_d2 * 8], vec![CANARY; width_d2 * 8]);
        // SAFETY: as above; both luma rows cover `width_d2` pairs.
        unsafe {
            crate::platform::format_conversion_neon::decompress_nv12_row_pair(
                &luma, &luma1, &uv_row, &mut got0, &mut got1, width_d2,
            );
        }
        assert_eq!(
            (got0, got1),
            (want, want1),
            "NEON NV12 pair, {width_d2} pairs"
        );

        let input = row(width_d2 * 4, 4);
        for leading_lum in [false, true] {
            let mut want = vec![CANARY; width_d2 * 8];
            decompress_422_row_scalar(&input, &mut want, width_d2, leading_lum);
            let mut got = vec![CANARY; width_d2 * 8];
            // SAFETY: as above; `input` holds `4 * width_d2` bytes.
            unsafe {
                crate::platform::format_conversion_neon::decompress_422_row(
                    &input,
                    &mut got,
                    width_d2,
                    leading_lum,
                );
            }
            assert_eq!(
                got, want,
                "NEON 4:2:2 (leading_lum {leading_lum}), {width_d2} words"
            );
        }
    }
}
