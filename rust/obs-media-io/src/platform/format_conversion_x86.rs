//! The x86_64 SSE2 block kernels for the UYVX compress conversions (#6151).
//!
//! Each function converts one pair of UYVX rows into the output row pair the
//! safe core borrows, translating the C macros in
//! `libobs/media-io/format-conversion.c.h` exactly. The loads are unaligned
//! because the safe API accepts arbitrary slices, where the C requires
//! 16-byte alignment. SSE2 is part of the x86_64 baseline, so there is no
//! runtime feature check; every other host keeps the scalar path.
//!
//! The stores go through raw pointers: the C writes each packed run with one
//! unaligned 32/16-bit store, and a bounds-checked slice per store left these
//! kernels at 1.30-1.69x the C (#6195). The safe core still hands each kernel
//! a slice that covers every byte the C writes, including the C's overwrite
//! past a width that is not a multiple of four.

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

/// `_mm_set1_epi16(0x00FF)`: U and V, each in its pixel's 16-bit word.
const UV_MASK: i16 = 0x00FF;

/// The 16 bytes of `line` at `at`.
#[inline(always)]
fn load(line: &[u8], at: usize) -> __m128i {
    // SAFETY: every caller passes a line of at least `blocks * 16` bytes and
    // `at < blocks * 16`; `_mm_loadu_si128` accepts any alignment.
    unsafe { _mm_loadu_si128(line.as_ptr().add(at).cast()) }
}

/// Stores the low 32 bits of `value` at `out + at`, native order.
///
/// # Safety
/// `out` is valid for at least `at + 4` bytes.
// PERF GUARD #6195: see ci/perf-guards.toml.
#[inline(always)]
unsafe fn store_low32(out: *mut u8, at: usize, value: __m128i) {
    // SAFETY: the caller guarantees the byte range.
    let low = unsafe { _mm_cvtsi128_si32(value) } as u32;
    unsafe { core::ptr::write_unaligned(out.add(at).cast::<u32>(), low) };
}

/// Stores the second 32 bits of `value` at `out + at`, native order.
///
/// # Safety
/// `out` is valid for at least `at + 4` bytes.
// PERF GUARD #6195: see ci/perf-guards.toml.
#[inline(always)]
unsafe fn store_high32(out: *mut u8, at: usize, value: __m128i) {
    // SAFETY: the caller guarantees the byte range.
    let high = unsafe { _mm_cvtsi128_si32(_mm_srli_si128::<4>(value)) } as u32;
    unsafe { core::ptr::write_unaligned(out.add(at).cast::<u32>(), high) };
}

/// The C `pack_shift`: the shifted-out byte of each pixel of both lines,
/// packed into the two 32-bit stores.
///
/// # Safety
/// `out` is valid for `pos0 + 4` and `pos1 + 4` bytes.
#[inline(always)]
unsafe fn pack_shift<const SHIFT: i32>(
    out: *mut u8,
    pos0: usize,
    pos1: usize,
    line1: __m128i,
    line2: __m128i,
    byte_mask: __m128i,
) {
    // SAFETY: SSE2 is part of the x86_64 baseline. The byte shift moves the
    // wanted byte to the low byte of each dword; masking there leaves the
    // same four bytes the C's mask-before-shift does. The two saturating
    // packs then keep the C's `packssdw`+`packuswb` pair.
    let pack_val = unsafe {
        let pack_val = _mm_packs_epi32(
            _mm_and_si128(_mm_srli_si128::<SHIFT>(line1), byte_mask),
            _mm_and_si128(_mm_srli_si128::<SHIFT>(line2), byte_mask),
        );
        _mm_packus_epi16(pack_val, pack_val)
    };
    unsafe {
        store_low32(out, pos0, pack_val);
        store_high32(out, pos1, pack_val);
    }
}

/// The average chain shared by `pack_ch_1plane` and `pack_ch_2plane`, up to
/// the final pack.
#[inline(always)]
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
///
/// # Safety
/// `chroma` is valid for at least `pos + 4` bytes.
#[inline(always)]
unsafe fn pack_ch_1plane(
    chroma: *mut u8,
    pos: usize,
    line1: __m128i,
    line2: __m128i,
    mask: __m128i,
) {
    let avg_val = chroma_shuffle(line1, line2, mask);
    // SAFETY: SSE2 is part of the x86_64 baseline.
    let avg_val = unsafe { pack_us8(avg_val) };
    unsafe { store_low32(chroma, pos, avg_val) };
}

/// The C `pack_ch_2plane`: the two chroma bytes the I420 planes take.
///
/// # Safety
/// `u` and `v` are valid for at least `pos + 2` bytes.
// PERF GUARD #6195: see ci/perf-guards.toml.
#[inline(always)]
unsafe fn pack_ch_2plane(
    u: *mut u8,
    v: *mut u8,
    pos: usize,
    line1: __m128i,
    line2: __m128i,
    mask: __m128i,
) {
    let avg_val = chroma_shuffle(line1, line2, mask);
    // SAFETY: SSE2 is part of the x86_64 baseline.
    let avg_val = unsafe {
        let avg_val = _mm_shufflelo_epi16::<CHROMA_DWORDS>(avg_val);
        pack_us8(avg_val)
    };
    // SAFETY: SSE2 is part of the x86_64 baseline; the caller guarantees the
    // two 16-bit destinations.
    let packed = unsafe { _mm_cvtsi128_si32(avg_val) } as u32;
    unsafe {
        core::ptr::write_unaligned(u.add(pos).cast::<u16>(), packed as u16);
        core::ptr::write_unaligned(v.add(pos).cast::<u16>(), (packed >> 16) as u16);
    }
}

/// Narrows eight 16-bit lanes to eight bytes.
///
/// The explicit `0x00FF` mask tells LLVM every lane is already in 0..=255,
/// so `_mm_packus_epi16` stays one `packuswb` instead of adding the
/// `pmaxsw`/`pminsw` clamps it emits for an unknown range (#6195).
///
/// # Safety
/// SSE2 is part of the x86_64 baseline.
#[inline(always)]
unsafe fn pack_us8(value: __m128i) -> __m128i {
    // SAFETY: SSE2 is part of the x86_64 baseline.
    unsafe {
        let narrowed = _mm_and_si128(value, _mm_set1_epi16(0x00FF));
        _mm_packus_epi16(narrowed, narrowed)
    }
}

/// The `0x000000FF` dword mask `pack_shift` applies after its byte shift.
///
/// It stays opaque: with a known mask LLVM replaces the mask/shift/pack with
/// a longer byte-unpack/shuffle sequence, where MSVC keeps the C's
/// mask/shift/pack chain (#6195). The opaque value costs the two
/// `pmaxsw`/`pminsw` saturation clamps LLVM adds around `packuswb`; that is
/// the residual `uyvx_to_i444` gap, where all three channels pack.
// PERF GUARD #6195: see ci/perf-guards.toml.
#[inline]
fn shifted_byte_mask() -> __m128i {
    // SAFETY: SSE2 is part of the x86_64 baseline.
    unsafe { _mm_set1_epi32(core::hint::black_box(0x0000_00FF)) }
}

/// Packs one pair of UYVX rows into luma and the two I420 chroma rows.
///
/// The caller's slices cover the C's writes, including the whole last block
/// when the width is not a multiple of four.
#[inline]
pub(crate) fn compress_uyvx_to_i420_rows(
    line1: &[u8],
    line2: &[u8],
    luma: &mut [u8],
    u_row: &mut [u8],
    v_row: &mut [u8],
    blocks: usize,
    lum_stride: usize,
) {
    let luma = luma.as_mut_ptr();
    let u_row = u_row.as_mut_ptr();
    let v_row = v_row.as_mut_ptr();
    // SAFETY: SSE2 is part of the x86_64 baseline.
    let byte_mask = shifted_byte_mask();
    let uv_mask = unsafe { _mm_set1_epi16(UV_MASK) };
    for i in 0..blocks {
        let (pixel, block) = (i * 4, i * 16);
        let (l1, l2) = (load(line1, block), load(line2, block));
        // SAFETY: `luma` holds `lum_stride + blocks * 4` bytes and the two
        // rows take the block's four luma bytes; `u_row`/`v_row` hold
        // `blocks * 2` bytes and take two each.
        unsafe {
            pack_shift::<1>(luma, pixel, lum_stride + pixel, l1, l2, byte_mask);
            pack_ch_2plane(u_row, v_row, i * 2, l1, l2, uv_mask);
        }
    }
}

/// Packs one pair of UYVX rows into luma and the interleaved NV12 row.
///
/// The caller's slices cover the C's writes, including the whole last block
/// when the width is not a multiple of four.
#[inline]
pub(crate) fn compress_uyvx_to_nv12_rows(
    line1: &[u8],
    line2: &[u8],
    luma: &mut [u8],
    chroma_row: &mut [u8],
    blocks: usize,
    lum_stride: usize,
) {
    let luma = luma.as_mut_ptr();
    let chroma_row = chroma_row.as_mut_ptr();
    // SAFETY: SSE2 is part of the x86_64 baseline.
    let byte_mask = shifted_byte_mask();
    let uv_mask = unsafe { _mm_set1_epi16(UV_MASK) };
    for i in 0..blocks {
        let (pixel, block) = (i * 4, i * 16);
        let (l1, l2) = (load(line1, block), load(line2, block));
        // SAFETY: `luma` holds `lum_stride + blocks * 4` bytes and the two
        // rows take the block's four luma bytes; `chroma_row` holds
        // `blocks * 4` bytes and takes four.
        unsafe {
            pack_shift::<1>(luma, pixel, lum_stride + pixel, l1, l2, byte_mask);
            pack_ch_1plane(chroma_row, pixel, l1, l2, uv_mask);
        }
    }
}

/// Splits one pair of UYVX rows into full-size luma, U and V rows.
///
/// The caller's slices cover the C's writes, including the whole last block
/// when the width is not a multiple of four.
///
/// This is the slowest of the three at parity: all three channels pack, so
/// each pays the two saturation clamps `pack_shift` gets from the opaque
/// mask (1080p minimum-of-batches: 1.15x the C, against 0.98x for
/// `uyvx_to_i420` and 1.08x for `uyvx_to_nv12`; #6195).
#[inline]
pub(crate) fn convert_uyvx_to_i444_rows(
    line1: &[u8],
    line2: &[u8],
    luma: &mut [u8],
    u_row: &mut [u8],
    v_row: &mut [u8],
    blocks: usize,
    stride: usize,
) {
    let luma = luma.as_mut_ptr();
    let u_row = u_row.as_mut_ptr();
    let v_row = v_row.as_mut_ptr();
    // SAFETY: SSE2 is part of the x86_64 baseline.
    let byte_mask = shifted_byte_mask();
    for i in 0..blocks {
        let (pixel, block) = (i * 4, i * 16);
        let (l1, l2) = (load(line1, block), load(line2, block));
        // SAFETY: each plane holds `stride + blocks * 4` bytes and takes the
        // block's four bytes from each of the two rows.
        unsafe {
            pack_shift::<1>(luma, pixel, stride + pixel, l1, l2, byte_mask);
            pack_shift::<0>(u_row, pixel, stride + pixel, l1, l2, byte_mask);
            pack_shift::<2>(v_row, pixel, stride + pixel, l1, l2, byte_mask);
        }
    }
}
