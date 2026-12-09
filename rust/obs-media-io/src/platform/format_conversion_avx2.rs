//! The x86_64 AVX2 block kernels for the UYVX compress conversions (#3206).
//!
//! Each function converts eight UYVX pixels of a row pair at a time, four per
//! 128-bit lane, and translates the same C operations as the SSE2 kernels in
//! `format_conversion_x86.rs`. The lane-local shuffles in `_mm256_*` keep the
//! per-128-bit semantics of every step, so the output is byte-identical.
//! The caller checks `avx2` and passes an even `blocks` (eight pixels); the
//! odd four-pixel block, and hosts without AVX2, stay on the SSE2 path.

#![allow(unsafe_code)] // AVX2 intrinsics, gated by the caller's feature check

use core::arch::x86_64::{
    __m128i, __m256i, _mm_cvtsi128_si32, _mm_storel_epi64, _mm256_add_epi64, _mm256_and_si256,
    _mm256_castsi256_si128, _mm256_extracti128_si256, _mm256_packs_epi32, _mm256_packus_epi16,
    _mm256_permutevar8x32_epi32, _mm256_set1_epi16, _mm256_set1_epi32, _mm256_setr_epi32,
    _mm256_shuffle_epi32, _mm256_shufflelo_epi16, _mm256_srai_epi16, _mm256_srli_si256,
};

/// `_MM_SHUFFLE(2, 3, 0, 1)`: swap the two 32-bit words of each 64-bit half.
const SWAP_DWORDS: i32 = 0b10_11_00_01;
/// `_MM_SHUFFLE(3, 1, 2, 0)`: dwords 0, 2, 1, 3.
const CHROMA_DWORDS: i32 = 0b11_01_10_00;
/// `_mm256_set1_epi16(0x00FF)`: U and V, each in its pixel's 16-bit word.
const UV_MASK: i16 = 0x00FF;

/// The 32 bytes of `line` at `at`.
#[inline(always)]
fn load(line: &[u8], at: usize) -> __m256i {
    // SAFETY: every caller passes a line of at least `blocks * 16` bytes and
    // `at < blocks * 16`; `_mm256_loadu_si256` accepts any alignment.
    unsafe { core::arch::x86_64::_mm256_loadu_si256(line.as_ptr().add(at).cast()) }
}

/// Stores the low 64 bits of `value` at `out + at`.
///
/// # Safety
/// `out` is valid for at least `at + 8` bytes.
#[inline(always)]
unsafe fn store_low64(out: *mut u8, at: usize, value: __m128i) {
    // SAFETY: the caller guarantees the byte range.
    unsafe { _mm_storel_epi64(out.add(at).cast(), value) };
}

/// The C `pack_shift` for two 16-byte blocks: the shifted-out bytes of both
/// input rows, eight pixels each.
///
/// # Safety
/// `out0` and `out1` are valid for at least `pos0 + 8` and `pos1 + 8` bytes.
#[inline(always)]
unsafe fn pack_shift<const SHIFT: i32>(
    out0: *mut u8,
    pos0: usize,
    out1: *mut u8,
    pos1: usize,
    line1: __m256i,
    line2: __m256i,
    byte_mask: __m256i,
) {
    // SAFETY: AVX2 is enabled for this function's callers. The dword mask
    // leaves the wanted channel in one byte of each dword; the lane-local
    // byte shift moves it to the low byte, exactly as the C does. The two
    // saturating packs keep the C's `packssdw` + `packuswb` pair. `packs`
    // interleaves the rows per 128-bit lane, so the dword permute gathers
    // each row's two four-pixel runs into one lane before the byte pack.
    let pack = unsafe {
        let a = _mm256_srli_si256::<SHIFT>(_mm256_and_si256(line1, byte_mask));
        let b = _mm256_srli_si256::<SHIFT>(_mm256_and_si256(line2, byte_mask));
        let pack = _mm256_packs_epi32(a, b);
        let pack = _mm256_permutevar8x32_epi32(pack, _mm256_setr_epi32(0, 1, 4, 5, 2, 3, 6, 7));
        _mm256_packus_epi16(pack, pack)
    };
    // SAFETY: the caller guarantees both eight-byte destinations.
    unsafe {
        store_low64(out0, pos0, _mm256_castsi256_si128(pack));
        store_low64(out1, pos1, _mm256_extracti128_si256::<1>(pack));
    }
}

/// The average chain shared by `pack_ch_1plane` and `pack_ch_2plane`, up to
/// the final pack: per 128-bit lane, the sums of the four pixel pairs' U and
/// V, then the pair of averages in each dword.
#[inline(always)]
fn chroma_shuffle(line1: __m256i, line2: __m256i, mask: __m256i) -> __m256i {
    // SAFETY: AVX2 is enabled for this function's callers. Each 16-bit lane
    // holds at most 510 after both adds, so the 64-bit adds carry no lane
    // into the next, exactly as in the C.
    unsafe {
        let add_val =
            _mm256_add_epi64(_mm256_and_si256(line1, mask), _mm256_and_si256(line2, mask));
        let avg_val = _mm256_add_epi64(add_val, _mm256_shuffle_epi32::<SWAP_DWORDS>(add_val));
        let avg_val = _mm256_srai_epi16::<2>(avg_val);
        _mm256_shuffle_epi32::<CHROMA_DWORDS>(avg_val)
    }
}

/// Packs one pair of UYVX rows into luma and the two I420 chroma rows.
///
/// # Safety
/// AVX2 is enabled, `blocks` is even and non-zero, `line1` and `line2` hold
/// `blocks * 16` bytes, `lum_stride` is at least 8 (the two eight-pixel row
/// runs must not overlap), and the output slices cover every byte the C
/// writes.
#[target_feature(enable = "avx2")]
pub(crate) unsafe fn compress_uyvx_to_i420_rows(
    line1: &[u8],
    line2: &[u8],
    luma: &mut [u8],
    u_row: &mut [u8],
    v_row: &mut [u8],
    blocks: usize,
    lum_stride: usize,
) {
    debug_assert!(blocks >= 2 && blocks.is_multiple_of(2));
    debug_assert!(lum_stride >= 8);
    let luma = luma.as_mut_ptr();
    let u_row = u_row.as_mut_ptr();
    let v_row = v_row.as_mut_ptr();
    let byte_mask = _mm256_set1_epi32(0x0000_FF00);
    let uv_mask = _mm256_set1_epi16(UV_MASK);
    let mut i = 0;
    while i < blocks {
        let (pixel, block) = (i * 4, i * 16);
        let (l1, l2) = (load(line1, block), load(line2, block));
        // SAFETY: the input lines cover both blocks; the luma row pair and
        // each chroma row cover the eight pixels' writes.
        unsafe {
            pack_shift::<1>(luma, pixel, luma, lum_stride + pixel, l1, l2, byte_mask);
            let avg = chroma_shuffle(l1, l2, uv_mask);
            let shuffled = _mm256_shufflelo_epi16::<CHROMA_DWORDS>(avg);
            let packed = _mm256_packus_epi16(shuffled, shuffled);
            let low = _mm_cvtsi128_si32(_mm256_castsi256_si128(packed)) as u32;
            let high = _mm_cvtsi128_si32(_mm256_extracti128_si256::<1>(packed)) as u32;
            let u = (low & 0xFFFF) | ((high & 0xFFFF) << 16);
            let v = (low >> 16) | ((high >> 16) << 16);
            core::ptr::write_unaligned(u_row.add(i * 2).cast::<u32>(), u);
            core::ptr::write_unaligned(v_row.add(i * 2).cast::<u32>(), v);
        }
        i += 2;
    }
}

/// Packs one pair of UYVX rows into luma and the interleaved NV12 row.
///
/// # Safety
/// Same as [`compress_uyvx_to_i420_rows`], with `chroma_row` covering the
/// C's writes.
#[target_feature(enable = "avx2")]
pub(crate) unsafe fn compress_uyvx_to_nv12_rows(
    line1: &[u8],
    line2: &[u8],
    luma: &mut [u8],
    chroma_row: &mut [u8],
    blocks: usize,
    lum_stride: usize,
) {
    debug_assert!(blocks >= 2 && blocks.is_multiple_of(2));
    debug_assert!(lum_stride >= 8);
    let luma = luma.as_mut_ptr();
    let chroma_row = chroma_row.as_mut_ptr();
    let byte_mask = _mm256_set1_epi32(0x0000_FF00);
    let uv_mask = _mm256_set1_epi16(UV_MASK);
    let mut i = 0;
    while i < blocks {
        let (pixel, block) = (i * 4, i * 16);
        let (l1, l2) = (load(line1, block), load(line2, block));
        // SAFETY: the input lines cover both blocks; the luma row pair and
        // the NV12 row cover the eight pixels' writes.
        unsafe {
            pack_shift::<1>(luma, pixel, luma, lum_stride + pixel, l1, l2, byte_mask);
            let avg = chroma_shuffle(l1, l2, uv_mask);
            let packed = _mm256_packus_epi16(avg, avg);
            let low = _mm_cvtsi128_si32(_mm256_castsi256_si128(packed)) as u32 as u64;
            let high = _mm_cvtsi128_si32(_mm256_extracti128_si256::<1>(packed)) as u32 as u64;
            core::ptr::write_unaligned(chroma_row.add(pixel).cast::<u64>(), low | (high << 32));
        }
        i += 2;
    }
}

/// Splits one pair of UYVX rows into full-size luma, U and V rows.
///
/// # Safety
/// Same as [`compress_uyvx_to_i420_rows`], with each plane covering the
/// C's writes.
#[target_feature(enable = "avx2")]
pub(crate) unsafe fn convert_uyvx_to_i444_rows(
    line1: &[u8],
    line2: &[u8],
    luma: &mut [u8],
    u_row: &mut [u8],
    v_row: &mut [u8],
    blocks: usize,
    stride: usize,
) {
    debug_assert!(blocks >= 2 && blocks.is_multiple_of(2));
    debug_assert!(stride >= 8);
    let luma = luma.as_mut_ptr();
    let u_row = u_row.as_mut_ptr();
    let v_row = v_row.as_mut_ptr();
    let lum_mask = _mm256_set1_epi32(0x0000_FF00);
    let u_mask = _mm256_set1_epi32(0x0000_00FF);
    let v_mask = _mm256_set1_epi32(0x00FF_0000);
    let mut i = 0;
    while i < blocks {
        let (pixel, block) = (i * 4, i * 16);
        let (l1, l2) = (load(line1, block), load(line2, block));
        // SAFETY: the input lines cover both blocks; each plane holds the
        // row pair and takes the eight pixels from each row.
        unsafe {
            pack_shift::<1>(luma, pixel, luma, stride + pixel, l1, l2, lum_mask);
            pack_shift::<0>(u_row, pixel, u_row, stride + pixel, l1, l2, u_mask);
            pack_shift::<2>(v_row, pixel, v_row, stride + pixel, l1, l2, v_mask);
        }
        i += 2;
    }
}

// ---- decompress row kernels (stubs until the GREEN commit) ----

/// Expands one I420 output row: eight pixels per AVX2 iteration.
///
/// # Safety
///
/// The CPU has AVX2, `luma` holds `2 * width_d2` bytes, `u_row` and
/// `v_row` hold `width_d2` bytes, and `out` holds `8 * width_d2` bytes.
pub(crate) unsafe fn decompress_420_row(
    _luma: &[u8],
    _u_row: &[u8],
    _v_row: &[u8],
    _out: &mut [u8],
    _width_d2: usize,
) {
    todo!("AVX2 decompress kernels land in the GREEN commit")
}

/// Expands one NV12 output row: eight pixels per AVX2 iteration.
///
/// # Safety
///
/// The CPU has AVX2, `luma` holds `2 * width_d2` bytes, `uv_row` holds
/// `2 * width_d2` bytes, and `out` holds `8 * width_d2` bytes.
pub(crate) unsafe fn decompress_nv12_row(
    _luma: &[u8],
    _uv_row: &[u8],
    _out: &mut [u8],
    _width_d2: usize,
) {
    todo!("AVX2 decompress kernels land in the GREEN commit")
}

/// Expands one packed 4:2:2 output row: eight input words per iteration.
///
/// # Safety
///
/// The CPU has AVX2, `input` holds `4 * width_d2` bytes, and `out` holds
/// `8 * width_d2` bytes.
pub(crate) unsafe fn decompress_422_row(
    _input: &[u8],
    _out: &mut [u8],
    _width_d2: usize,
    _leading_lum: bool,
) {
    todo!("AVX2 decompress kernels land in the GREEN commit")
}
