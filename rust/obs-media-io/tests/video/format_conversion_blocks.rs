//! Tier 1: the UYVX block kernels pinned byte for byte (#6151).
//!
//! Each case converts two rows of eight pixels, two whole blocks. The last
//! block writes the two bytes past a six-pixel width too, as in the C, so
//! the expected luma rows are eight bytes wide. The x86_64 SSE2 path and the
//! scalar fallback must both reproduce the literals, and the public
//! functions must place a row pair at an arbitrary `start_y`.

use obs_media_io::format_conversion::{
    compress_uyvx_to_i420, compress_uyvx_to_i420_scalar, compress_uyvx_to_nv12,
    compress_uyvx_to_nv12_scalar, convert_uyvx_to_i444, convert_uyvx_to_i444_scalar,
};

const CANARY: u8 = 0xA5;

/// Two blocks: a width of 5 to 8 pixels.
const BLOCKS: usize = 2;
const BYTES: usize = BLOCKS * 4;
/// Roomier than the width, so the over-written bytes stay on the row.
const LUM_STRIDE: usize = 12;

/// Row 0, pixels 0-7, as `(U, Y, V)`; X is filler.
const ROW1: [(u8, u8, u8); 8] = [
    (0x10, 0x01, 0x11),
    (0x20, 0x02, 0x21),
    (0x30, 0x03, 0x31),
    (0x40, 0x04, 0x41),
    (0x50, 0x09, 0x51),
    (0x60, 0x0A, 0x61),
    (0x70, 0x0B, 0x71),
    (0x80, 0x0C, 0x81),
];

/// Row 1, pixels 0-7.
const ROW2: [(u8, u8, u8); 8] = [
    (0x90, 0x05, 0x91),
    (0xA0, 0x06, 0xA1),
    (0xB0, 0x07, 0xB1),
    (0xC0, 0x08, 0xC1),
    (0xD0, 0x0D, 0xD1),
    (0xE0, 0x0E, 0xE1),
    (0xF0, 0x0F, 0xF1),
    (0x00, 0x10, 0x01),
];

const LUMA1: [u8; 8] = [0x01, 0x02, 0x03, 0x04, 0x09, 0x0A, 0x0B, 0x0C];
const LUMA2: [u8; 8] = [0x05, 0x06, 0x07, 0x08, 0x0D, 0x0E, 0x0F, 0x10];

const U444_1: [u8; 8] = [0x10, 0x20, 0x30, 0x40, 0x50, 0x60, 0x70, 0x80];
const U444_2: [u8; 8] = [0x90, 0xA0, 0xB0, 0xC0, 0xD0, 0xE0, 0xF0, 0x00];
const V444_1: [u8; 8] = [0x11, 0x21, 0x31, 0x41, 0x51, 0x61, 0x71, 0x81];
const V444_2: [u8; 8] = [0x91, 0xA1, 0xB1, 0xC1, 0xD1, 0xE1, 0xF1, 0x01];

/// U and V for I420: `(a + b + c + d) >> 2` for pixels 0-1 then 2-3.
const U420: [u8; 4] = [0x58, 0x78, 0x98, 0x78];
const V420: [u8; 4] = [0x59, 0x79, 0x99, 0x79];
/// NV12 interleaves each pair: `U0 V0 U1 V1` per block.
const NV12: [u8; 8] = [0x58, 0x59, 0x78, 0x79, 0x98, 0x99, 0x78, 0x79];

fn uyvx_row(pixels: &[(u8, u8, u8)]) -> Vec<u8> {
    pixels
        .iter()
        .flat_map(|&(u, y, v)| [u, y, v, 0xEE])
        .collect()
}

fn luma_pair() -> Vec<u8> {
    let mut luma = vec![CANARY; LUM_STRIDE + BYTES];
    luma[..BYTES].copy_from_slice(&LUMA1);
    luma[LUM_STRIDE..LUM_STRIDE + BYTES].copy_from_slice(&LUMA2);
    luma
}

fn plane_pair(row0: &[u8; 8], row1: &[u8; 8]) -> Vec<u8> {
    let mut plane = vec![CANARY; LUM_STRIDE + BYTES];
    plane[..BYTES].copy_from_slice(row0);
    plane[LUM_STRIDE..LUM_STRIDE + BYTES].copy_from_slice(row1);
    plane
}

type Rows420 = fn(&[u8], &[u8], &mut [u8], &mut [u8], &mut [u8], usize, usize);
type RowsNv12 = fn(&[u8], &[u8], &mut [u8], &mut [u8], usize, usize);

#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
const DISPATCH_I420: Rows420 = |a, b, y, u, v, blocks, stride| {
    crate::platform::compress_uyvx_to_i420_rows(blocks, stride)(a, b, y, u, v);
};
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
const DISPATCH_NV12: RowsNv12 = |a, b, y, uv, blocks, stride| {
    crate::platform::compress_uyvx_to_nv12_rows(blocks, stride)(a, b, y, uv);
};
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
const DISPATCH_I444: Rows420 = |a, b, y, u, v, blocks, stride| {
    crate::platform::convert_uyvx_to_i444_rows(blocks, stride)(a, b, y, u, v);
};

fn run_420(f: Rows420, line1: &[u8], line2: &[u8]) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let mut luma = vec![CANARY; LUM_STRIDE + BYTES];
    let mut u = vec![CANARY; BLOCKS * 2];
    let mut v = vec![CANARY; BLOCKS * 2];
    f(line1, line2, &mut luma, &mut u, &mut v, BLOCKS, LUM_STRIDE);
    (luma, u, v)
}

fn run_nv12(f: RowsNv12, line1: &[u8], line2: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let mut luma = vec![CANARY; LUM_STRIDE + BYTES];
    let mut chroma = vec![CANARY; BLOCKS * 4];
    f(line1, line2, &mut luma, &mut chroma, BLOCKS, LUM_STRIDE);
    (luma, chroma)
}

fn run_444(f: Rows420, line1: &[u8], line2: &[u8]) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let mut luma = vec![CANARY; LUM_STRIDE + BYTES];
    let mut u = vec![CANARY; LUM_STRIDE + BYTES];
    let mut v = vec![CANARY; LUM_STRIDE + BYTES];
    f(line1, line2, &mut luma, &mut u, &mut v, BLOCKS, LUM_STRIDE);
    (luma, u, v)
}

#[test]
fn i420_blocks_match_pinned_bytes() {
    let (line1, line2) = (uyvx_row(&ROW1), uyvx_row(&ROW2));
    let expected = (luma_pair(), U420.to_vec(), V420.to_vec());

    assert_eq!(
        run_420(compress_uyvx_to_i420_scalar, &line1, &line2),
        expected
    );
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    assert_eq!(run_420(DISPATCH_I420, &line1, &line2), expected);
}

#[test]
fn nv12_blocks_match_pinned_bytes() {
    let (line1, line2) = (uyvx_row(&ROW1), uyvx_row(&ROW2));
    let expected = (luma_pair(), NV12.to_vec());

    assert_eq!(
        run_nv12(compress_uyvx_to_nv12_scalar, &line1, &line2),
        expected
    );
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    assert_eq!(run_nv12(DISPATCH_NV12, &line1, &line2), expected);
}

#[test]
fn i444_blocks_match_pinned_bytes() {
    let (line1, line2) = (uyvx_row(&ROW1), uyvx_row(&ROW2));
    let expected = (
        luma_pair(),
        plane_pair(&U444_1, &U444_2),
        plane_pair(&V444_1, &V444_2),
    );

    assert_eq!(
        run_444(convert_uyvx_to_i444_scalar, &line1, &line2),
        expected
    );
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    assert_eq!(run_444(DISPATCH_I444, &line1, &line2), expected);
}

/// The AVX2 kernels are called directly, not through the dispatch wrapper,
/// so a host with AVX2 exercises the eight-pixel path rather than the SSE2
/// fallback. Eight pixels is two blocks, the smallest AVX2 iteration.
#[cfg(target_arch = "x86_64")]
#[test]
#[allow(unsafe_code)] // the kernels are `unsafe fn` for their destination slices
fn avx2_blocks_match_pinned_bytes() {
    if !std::arch::is_x86_feature_detected!("avx2") {
        return;
    }
    let (line1, line2) = (uyvx_row(&ROW1), uyvx_row(&ROW2));

    let (mut luma, mut u, mut v) = (
        vec![CANARY; LUM_STRIDE + BYTES],
        vec![CANARY; BLOCKS * 2],
        vec![CANARY; BLOCKS * 2],
    );
    // SAFETY: every destination covers the bytes the C writes.
    unsafe {
        crate::platform::format_conversion_avx2::compress_uyvx_to_i420_rows(
            &line1, &line2, &mut luma, &mut u, &mut v, BLOCKS, LUM_STRIDE,
        );
    }
    assert_eq!((luma, u, v), (luma_pair(), U420.to_vec(), V420.to_vec()));

    let (mut luma, mut chroma) = (vec![CANARY; LUM_STRIDE + BYTES], vec![CANARY; BLOCKS * 4]);
    // SAFETY: as above.
    unsafe {
        crate::platform::format_conversion_avx2::compress_uyvx_to_nv12_rows(
            &line1,
            &line2,
            &mut luma,
            &mut chroma,
            BLOCKS,
            LUM_STRIDE,
        );
    }
    assert_eq!((luma, chroma), (luma_pair(), NV12.to_vec()));

    let (mut luma, mut u, mut v) = (
        vec![CANARY; LUM_STRIDE + BYTES],
        vec![CANARY; LUM_STRIDE + BYTES],
        vec![CANARY; LUM_STRIDE + BYTES],
    );
    // SAFETY: as above.
    unsafe {
        crate::platform::format_conversion_avx2::convert_uyvx_to_i444_rows(
            &line1, &line2, &mut luma, &mut u, &mut v, BLOCKS, LUM_STRIDE,
        );
    }
    assert_eq!(
        (luma, u, v),
        (
            luma_pair(),
            plane_pair(&U444_1, &U444_2),
            plane_pair(&V444_1, &V444_2),
        )
    );
}

/// Four UYVX rows of eight pixels; rows 2 and 3 are [`ROW1`] and [`ROW2`].
fn four_rows() -> Vec<u8> {
    let mut input = vec![CANARY; 4 * 32];
    input[2 * 32..2 * 32 + 32].copy_from_slice(&uyvx_row(&ROW1));
    input[3 * 32..3 * 32 + 32].copy_from_slice(&uyvx_row(&ROW2));
    input
}

#[test]
fn public_i420_places_row_pair_at_start_y() {
    let input = four_rows();
    let mut lum = [CANARY; 4 * 8];
    let mut u = [CANARY; 2 * 4];
    let mut v = [CANARY; 2 * 4];
    compress_uyvx_to_i420(
        &input[..],
        32,
        2,
        4,
        [&mut lum[..], &mut u[..], &mut v[..]],
        &[8, 4, 4],
    );

    assert!(lum[..16].iter().all(|&b| b == CANARY));
    assert_eq!(&lum[16..24], &LUMA1);
    assert_eq!(&lum[24..32], &LUMA2);
    assert!(u[..4].iter().all(|&b| b == CANARY));
    assert!(v[..4].iter().all(|&b| b == CANARY));
    assert_eq!(&u[4..8], &U420);
    assert_eq!(&v[4..8], &V420);
}

#[test]
fn public_nv12_places_row_pair_at_start_y() {
    let input = four_rows();
    let mut lum = [CANARY; 4 * 8];
    let mut chroma = [CANARY; 2 * 8];
    compress_uyvx_to_nv12(
        &input[..],
        32,
        2,
        4,
        [&mut lum[..], &mut chroma[..]],
        &[8, 8, 8],
    );

    assert!(lum[..16].iter().all(|&b| b == CANARY));
    assert_eq!(&lum[16..24], &LUMA1);
    assert_eq!(&lum[24..32], &LUMA2);
    assert!(chroma[..8].iter().all(|&b| b == CANARY));
    assert_eq!(&chroma[8..16], &NV12);
}

#[test]
fn public_i444_places_row_pair_at_start_y() {
    let input = four_rows();
    let mut lum = [CANARY; 4 * 8];
    let mut u = [CANARY; 4 * 8];
    let mut v = [CANARY; 4 * 8];
    convert_uyvx_to_i444(
        &input[..],
        32,
        2,
        4,
        [&mut lum[..], &mut u[..], &mut v[..]],
        8,
    );

    for (plane, row1, row2) in [
        (&lum, &LUMA1, &LUMA2),
        (&u, &U444_1, &U444_2),
        (&v, &V444_1, &V444_2),
    ] {
        assert!(plane[..16].iter().all(|&b| b == CANARY));
        assert_eq!(&plane[16..24], row1);
        assert_eq!(&plane[24..32], row2);
    }
}

/// The C advances four pixels per block, so a width that is not a multiple of
/// four still converts the whole last block and writes up to three bytes past
/// the width. Compare the x86 kernel with the scalar for every small block
/// count and an odd linesize; both are given slices that cover exactly the
/// bytes the C writes, and the canaries outside them must stay untouched.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
#[test]
fn odd_width_and_linesize_match_scalar() {
    let line = |len: usize, seed: u32| -> Vec<u8> {
        (0..len)
            .map(|i| (i as u32).wrapping_mul(seed).wrapping_add(7) as u8)
            .collect()
    };

    for blocks in 1..=9 {
        let line_len = blocks * 16;
        let (line1, line2) = (line(line_len, 37), line(line_len, 53));

        for stride in [1usize, 2, 3, 5, 6, 7, 9, 12, 13, 15, 16, 17, 24, 32] {
            let run420 = |f: Rows420| {
                let mut luma = vec![CANARY; stride + blocks * 4];
                let mut u = vec![CANARY; blocks * 2];
                let mut v = vec![CANARY; blocks * 2];
                f(&line1, &line2, &mut luma, &mut u, &mut v, blocks, stride);
                (luma, u, v)
            };
            assert_eq!(
                run420(compress_uyvx_to_i420_scalar),
                run420(DISPATCH_I420),
                "i420, {blocks} blocks, stride {stride}"
            );

            let run_nv12 = |f: RowsNv12| {
                let mut luma = vec![CANARY; stride + blocks * 4];
                let mut chroma = vec![CANARY; blocks * 4];
                f(&line1, &line2, &mut luma, &mut chroma, blocks, stride);
                (luma, chroma)
            };
            assert_eq!(
                run_nv12(compress_uyvx_to_nv12_scalar),
                run_nv12(DISPATCH_NV12),
                "nv12, {blocks} blocks, stride {stride}"
            );

            let run_444 = |f: Rows420| {
                let mut luma = vec![CANARY; stride + blocks * 4];
                let mut u = vec![CANARY; stride + blocks * 4];
                let mut v = vec![CANARY; stride + blocks * 4];
                f(&line1, &line2, &mut luma, &mut u, &mut v, blocks, stride);
                (luma, u, v)
            };
            assert_eq!(
                run_444(convert_uyvx_to_i444_scalar),
                run_444(DISPATCH_I444),
                "i444, {blocks} blocks, stride {stride}"
            );
        }
    }
}

#[test]
fn aarch64_neon_format_kernels_wired() {
    let src = include_str!("../../src/platform/mod.rs");
    assert!(
        src.contains("target_arch = \"aarch64\"") && src.contains("format_conversion_neon"),
        "platform/mod.rs should wire AArch64 NEON format conversion kernels (#6576)"
    );
}

/// Exercise odd vector prefixes and tails on both aligned and deliberately
/// misaligned slices. Short strides can overlap across chunks; canaries
/// outside every borrowed row must be unchanged.
#[cfg(target_arch = "x86_64")]
#[test]
fn avx2_odd_compress_tail_matches_scalar() {
    if !std::arch::is_x86_feature_detected!("avx2") {
        return;
    }
    use crate::platform::format_conversion_avx2 as avx2;
    let mut state = 0x7f4a7c15_u32;
    let mut random = |len| {
        (0..len)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state as u8
            })
            .collect::<Vec<_>>()
    };
    for blocks in [3, 5, 7, 17, 63, 481] {
        let bytes = blocks * 4;
        for stride in [8, 9, bytes - 3, bytes - 1, bytes, bytes + 13] {
            for offset in [0, 1, 7, 15, 31] {
                let line1 = random(offset + bytes * 4);
                let line2 = random(offset + bytes * 4);
                let a = &line1[offset..];
                let b = &line2[offset..];
                let end = offset + stride + bytes;
                type OddRows =
                    unsafe fn(&[u8], &[u8], &mut [u8], &mut [u8], &mut [u8], usize, usize);
                let compare = |kernel: OddRows, scalar: Rows420, chroma_end: usize| {
                    let mut y = vec![CANARY; end + 11];
                    let mut u = vec![CANARY; chroma_end + 11];
                    let mut v = u.clone();
                    let (mut ry, mut ru, mut rv) = (y.clone(), u.clone(), v.clone());
                    // SAFETY: AVX2 was detected above; each slice covers the
                    // exact input/output bytes and the block count/stride
                    // satisfy the odd kernel's requirements.
                    unsafe {
                        kernel(
                            a,
                            b,
                            &mut y[offset..end],
                            &mut u[offset..chroma_end],
                            &mut v[offset..chroma_end],
                            blocks,
                            stride,
                        );
                    }
                    scalar(
                        a,
                        b,
                        &mut ry[offset..end],
                        &mut ru[offset..chroma_end],
                        &mut rv[offset..chroma_end],
                        blocks,
                        stride,
                    );
                    assert_eq!(
                        (y, u, v),
                        (ry, ru, rv),
                        "blocks={blocks}, stride={stride}, offset={offset}, chroma_end={chroma_end}"
                    );
                };
                compare(
                    avx2::compress_uyvx_to_i420_odd,
                    compress_uyvx_to_i420_scalar,
                    offset + bytes / 2,
                );
                compare(
                    avx2::convert_uyvx_to_i444_odd,
                    convert_uyvx_to_i444_scalar,
                    end,
                );

                let mut y = vec![CANARY; end + 11];
                let mut uv = vec![CANARY; offset + bytes + 11];
                let (mut ry, mut ruv) = (y.clone(), uv.clone());
                // SAFETY: the same eligibility and bounds hold for NV12.
                unsafe {
                    avx2::compress_uyvx_to_nv12_odd(
                        a,
                        b,
                        &mut y[offset..end],
                        &mut uv[offset..offset + bytes],
                        blocks,
                        stride,
                    );
                }
                compress_uyvx_to_nv12_scalar(
                    a,
                    b,
                    &mut ry[offset..end],
                    &mut ruv[offset..offset + bytes],
                    blocks,
                    stride,
                );
                assert_eq!(
                    (y, uv),
                    (ry, ruv),
                    "NV12, blocks={blocks}, stride={stride}, offset={offset}"
                );
            }
        }
    }
}

/// Observe the kernel actually called through the row dispatch, not just
/// byte parity (the SSE2 fallback produces the same bytes).
#[cfg(target_arch = "x86_64")]
#[test]
fn avx2_odd_compress_dispatch_selects_bulk_prefix() {
    use crate::platform::format_conversion_avx2::ODD_COMPRESS_CALLS;

    let avx2 = std::arch::is_x86_feature_detected!("avx2");
    for (blocks, stride, eligible) in [
        (1, 16, false),
        (2, 16, false),
        (3, 7, false),
        (3, 8, true),
        (5, 20, true),
        (481, 1924, true),
    ] {
        let bytes = blocks * 4;
        let a = vec![31; blocks * 16];
        let b = vec![97; blocks * 16];
        let mut y = vec![CANARY; stride + bytes];
        let mut u = vec![CANARY; stride + bytes];
        let mut v = u.clone();
        let expected = usize::from(avx2 && eligible);

        ODD_COMPRESS_CALLS.set(0);
        DISPATCH_I420(&a, &b, &mut y, &mut u, &mut v, blocks, stride);
        assert_eq!(
            ODD_COMPRESS_CALLS.get(),
            expected,
            "I420: {blocks}, {stride}"
        );
        ODD_COMPRESS_CALLS.set(0);
        DISPATCH_NV12(&a, &b, &mut y, &mut u, blocks, stride);
        assert_eq!(
            ODD_COMPRESS_CALLS.get(),
            expected,
            "NV12: {blocks}, {stride}"
        );
        ODD_COMPRESS_CALLS.set(0);
        DISPATCH_I444(&a, &b, &mut y, &mut u, &mut v, blocks, stride);
        assert_eq!(
            ODD_COMPRESS_CALLS.get(),
            expected,
            "I444: {blocks}, {stride}"
        );
    }
}
