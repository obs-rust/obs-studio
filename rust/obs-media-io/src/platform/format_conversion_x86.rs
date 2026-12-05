//! The x86_64 SSE2 block kernels for the UYVX compress conversions (#6151).
//!
//! Each function converts one pair of UYVX rows into the output row pair the
//! safe core borrows, translating the C macros in
//! `libobs/media-io/format-conversion.c.h` exactly. The loads are unaligned
//! because the safe API accepts arbitrary slices, where the C requires
//! 16-byte alignment. SSE2 is part of the x86_64 baseline, so there is no
//! runtime feature check; every other host keeps the scalar path.

#![allow(unsafe_code)] // SSE2 intrinsics, baseline on x86_64

use core::arch::x86_64::{
    __m128i, _mm_add_epi64, _mm_and_si128, _mm_cvtsi128_si32, _mm_loadu_si128, _mm_packs_epi32,
    _mm_packus_epi16, _mm_set1_epi16, _mm_set1_epi32, _mm_shuffle_epi32, _mm_shufflelo_epi16,
    _mm_srai_epi16, _mm_srli_si128,
};

/// `_MM_SHUFFLE(2, 3, 0, 1)`: swap the two 32-bit words of each 64-bit half.
const SWAP_DWORDS: i32 = 0b10_11_00_01;
/// `_MM_SHUFFLE(3, 1, 2, 0)`: dwords 0, 2, 1, 3.
const CHROMA_DWORDS: i32 = 0b11_01_10_00;

/// `_mm_set1_epi32(0x0000FF00)`: the luma byte of each UYVX pixel.
const LUMA_MASK: i32 = 0x0000_FF00;
/// `_mm_set1_epi32(0x000000FF)`: the U byte of each UYVX pixel.
const U_MASK: i32 = 0x0000_00FF;
/// `_mm_set1_epi32(0x00FF0000)`: the V byte of each UYVX pixel.
const V_MASK: i32 = 0x00FF_0000;
/// `_mm_set1_epi16(0x00FF)`: U and V, each in its pixel's 16-bit word.
const UV_MASK: i16 = 0x00FF;

/// The 16 bytes of `line` at `at`.
#[inline]
fn load(line: &[u8], at: usize) -> __m128i {
    // SAFETY: every caller passes a line of at least `blocks * 16` bytes and
    // `at < blocks * 16`; `_mm_loadu_si128` accepts any alignment.
    unsafe { _mm_loadu_si128(line.as_ptr().add(at).cast()) }
}

/// Stores the low 32 bits of `value` at `out[at..at + 4]`, native order.
// PERF GUARD #6195: see ci/perf-guards.toml.
#[inline]
fn store_low32(out: &mut [u8], at: usize, value: __m128i) {
    // SAFETY: SSE2 is part of the x86_64 baseline.
    let low = unsafe { _mm_cvtsi128_si32(value) };
    out[at..at + 4].copy_from_slice(&low.to_ne_bytes());
}

/// Stores the second 32 bits of `value` at `out[at..at + 4]`.
// PERF GUARD #6195: see ci/perf-guards.toml.
#[inline]
fn store_high32(out: &mut [u8], at: usize, value: __m128i) {
    // SAFETY: SSE2 is part of the x86_64 baseline.
    let high = unsafe { _mm_cvtsi128_si32(_mm_srli_si128::<4>(value)) };
    out[at..at + 4].copy_from_slice(&high.to_ne_bytes());
}

/// The C `pack_shift`: `mask`'s byte of each pixel of both lines, shifted
/// into the low byte and packed into the two 32-bit stores.
#[inline]
fn pack_shift<const SHIFT: i32>(
    out: &mut [u8],
    pos0: usize,
    pos1: usize,
    line1: __m128i,
    line2: __m128i,
    mask: __m128i,
) {
    // SAFETY: SSE2 is part of the x86_64 baseline; every value is 0..=255,
    // so neither saturating pack changes it.
    let pack_val = unsafe {
        let pack_val = _mm_packs_epi32(
            _mm_srli_si128::<SHIFT>(_mm_and_si128(line1, mask)),
            _mm_srli_si128::<SHIFT>(_mm_and_si128(line2, mask)),
        );
        _mm_packus_epi16(pack_val, pack_val)
    };
    store_low32(out, pos0, pack_val);
    store_high32(out, pos1, pack_val);
}

/// The C `pack_val`: `mask`'s byte of each pixel of both lines, packed into
/// the two 32-bit stores.
#[inline]
fn pack_val(
    out: &mut [u8],
    pos0: usize,
    pos1: usize,
    line1: __m128i,
    line2: __m128i,
    mask: __m128i,
) {
    // SAFETY: SSE2 is part of the x86_64 baseline; every value is 0..=255,
    // so neither saturating pack changes it.
    let pack_val = unsafe {
        let pack_val = _mm_packs_epi32(_mm_and_si128(line1, mask), _mm_and_si128(line2, mask));
        _mm_packus_epi16(pack_val, pack_val)
    };
    store_low32(out, pos0, pack_val);
    store_high32(out, pos1, pack_val);
}

/// The average chain shared by `pack_ch_1plane` and `pack_ch_2plane`, up to
/// the final pack.
#[inline]
fn chroma_shuffle(line1: __m128i, line2: __m128i, mask: __m128i) -> __m128i {
    // SAFETY: SSE2 is part of the x86_64 baseline. Each 16-bit lane holds at
    // most 510 after both adds, so the 64-bit adds carry no lane into the
    // next, exactly as in the C.
    unsafe {
        let add_val = _mm_add_epi64(_mm_and_si128(line1, mask), _mm_and_si128(line2, mask));
        let avg_val = _mm_add_epi64(add_val, _mm_shuffle_epi32::<SWAP_DWORDS>(add_val));
        let avg_val = _mm_srai_epi16::<2>(avg_val);
        _mm_shuffle_epi32::<CHROMA_DWORDS>(avg_val)
    }
}

/// The C `pack_ch_1plane`: the interleaved `U0 V0 U1 V1` NV12 block.
#[inline]
fn pack_ch_1plane(chroma: &mut [u8], pos: usize, line1: __m128i, line2: __m128i, mask: __m128i) {
    let avg_val = chroma_shuffle(line1, line2, mask);
    // SAFETY: SSE2 is part of the x86_64 baseline.
    let avg_val = unsafe { _mm_packus_epi16(avg_val, avg_val) };
    store_low32(chroma, pos, avg_val);
}

/// The C `pack_ch_2plane`: the two chroma bytes the I420 planes take.
// PERF GUARD #6195: see ci/perf-guards.toml.
#[inline]
fn pack_ch_2plane(
    u: &mut [u8],
    v: &mut [u8],
    pos: usize,
    line1: __m128i,
    line2: __m128i,
    mask: __m128i,
) {
    let avg_val = chroma_shuffle(line1, line2, mask);
    // SAFETY: SSE2 is part of the x86_64 baseline.
    let avg_val = unsafe {
        let avg_val = _mm_shufflelo_epi16::<CHROMA_DWORDS>(avg_val);
        _mm_packus_epi16(avg_val, avg_val)
    };
    let packed = unsafe { _mm_cvtsi128_si32(avg_val) } as u32;
    u[pos..pos + 2].copy_from_slice(&(packed as u16).to_ne_bytes());
    v[pos..pos + 2].copy_from_slice(&((packed >> 16) as u16).to_ne_bytes());
}

/// Packs one pair of UYVX rows into luma and the two I420 chroma rows.
pub(crate) fn compress_uyvx_to_i420_rows(
    line1: &[u8],
    line2: &[u8],
    luma: &mut [u8],
    u_row: &mut [u8],
    v_row: &mut [u8],
    blocks: usize,
    lum_stride: usize,
) {
    // SAFETY: SSE2 is part of the x86_64 baseline.
    let (lum_mask, uv_mask) = unsafe { (_mm_set1_epi32(LUMA_MASK), _mm_set1_epi16(UV_MASK)) };
    for i in 0..blocks {
        let (pixel, block) = (i * 4, i * 16);
        let (l1, l2) = (load(line1, block), load(line2, block));
        pack_shift::<1>(luma, pixel, lum_stride + pixel, l1, l2, lum_mask);
        pack_ch_2plane(u_row, v_row, i * 2, l1, l2, uv_mask);
    }
}

/// Packs one pair of UYVX rows into luma and the interleaved NV12 row.
pub(crate) fn compress_uyvx_to_nv12_rows(
    line1: &[u8],
    line2: &[u8],
    luma: &mut [u8],
    chroma_row: &mut [u8],
    blocks: usize,
    lum_stride: usize,
) {
    // SAFETY: SSE2 is part of the x86_64 baseline.
    let (lum_mask, uv_mask) = unsafe { (_mm_set1_epi32(LUMA_MASK), _mm_set1_epi16(UV_MASK)) };
    for i in 0..blocks {
        let (pixel, block) = (i * 4, i * 16);
        let (l1, l2) = (load(line1, block), load(line2, block));
        pack_shift::<1>(luma, pixel, lum_stride + pixel, l1, l2, lum_mask);
        pack_ch_1plane(chroma_row, pixel, l1, l2, uv_mask);
    }
}

/// Splits one pair of UYVX rows into full-size luma, U and V rows.
pub(crate) fn convert_uyvx_to_i444_rows(
    line1: &[u8],
    line2: &[u8],
    luma: &mut [u8],
    u_row: &mut [u8],
    v_row: &mut [u8],
    blocks: usize,
    stride: usize,
) {
    // SAFETY: SSE2 is part of the x86_64 baseline.
    let (lum_mask, u_mask, v_mask) = unsafe {
        (
            _mm_set1_epi32(LUMA_MASK),
            _mm_set1_epi32(U_MASK),
            _mm_set1_epi32(V_MASK),
        )
    };
    for i in 0..blocks {
        let (pixel, block) = (i * 4, i * 16);
        let (l1, l2) = (load(line1, block), load(line2, block));
        pack_shift::<1>(luma, pixel, stride + pixel, l1, l2, lum_mask);
        pack_val(u_row, pixel, stride + pixel, l1, l2, u_mask);
        pack_shift::<2>(v_row, pixel, stride + pixel, l1, l2, v_mask);
    }
}
