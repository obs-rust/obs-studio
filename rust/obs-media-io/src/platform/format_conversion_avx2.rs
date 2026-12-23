//! The x86_64 AVX2 kernels for the UYVX format conversions (#3206).
//!
//! The compress kernels convert eight UYVX pixels of a row pair at a time,
//! four per 128-bit lane, and translate the same C operations as the SSE2
//! kernels in `format_conversion_x86.rs`. The lane-local shuffles in
//! `_mm256_*` keep the per-128-bit semantics of every step, so the output is
//! byte-identical. The caller checks `avx2` and passes an even `blocks`
//! (eight pixels); the odd-row wrapper splits an even AVX2 prefix from the
//! final SSE2 block. Hosts without AVX2 stay on the SSE2 path.
//!
//! The decompress kernels expand eight pixels per store for the three
//! scalar-C `decompress_*` functions: four I420 chroma pairs, four NV12
//! pairs, and eight packed 4:2:2 words an iteration, each finishing on the
//! scalar row. NV12 converts both output rows of a pair in one pass, sharing
//! the UV load and expanded chroma. The caller checks `avx2` and a width of at
//! least one full vector; the scalar row covers the rest.

#![allow(unsafe_code)] // AVX2 intrinsics, gated by the caller's feature check

use core::arch::x86_64::{
    __m128i, __m256i, _mm_cvtepu16_epi32, _mm_cvtsi32_si128, _mm_cvtsi128_si32, _mm_loadl_epi64,
    _mm_storel_epi64, _mm_unpacklo_epi8, _mm256_add_epi64, _mm256_and_si256,
    _mm256_broadcastsi128_si256, _mm256_castsi256_si128, _mm256_cvtepu8_epi32,
    _mm256_extracti128_si256, _mm256_loadu_si256, _mm256_or_si256, _mm256_packs_epi32,
    _mm256_packus_epi16, _mm256_permute2x128_si256, _mm256_permutevar8x32_epi32, _mm256_set1_epi16,
    _mm256_set1_epi32, _mm256_setr_epi32, _mm256_shuffle_epi32, _mm256_shufflelo_epi16,
    _mm256_slli_epi32, _mm256_srai_epi16, _mm256_srli_epi32, _mm256_srli_si256,
    _mm256_storeu_si256, _mm256_unpackhi_epi32, _mm256_unpacklo_epi32,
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

#[cfg(test)]
std::thread_local! {
    pub(crate) static ODD_COMPRESS_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

// Keep the even-row kernel unchanged. On an odd row, process the even
// prefix with AVX2 and finish the last four pixels in SSE2. The second
// row's stride remains measured from the first row in the sliced output,
// so overlapping rows preserve the original block order.
macro_rules! odd_compress {
    ($name:ident, $even:ident, $($plane:ident : $offset:expr),+) => {
        /// # Safety
        /// AVX2 is enabled, `blocks` is odd and at least three, `stride >= 8`,
        /// and the slices cover the input and output bytes for every block.
        #[target_feature(enable = "avx2")]
        pub(crate) unsafe fn $name(
            line1: &[u8], line2: &[u8], luma: &mut [u8],
            $($plane: &mut [u8],)+
            blocks: usize, stride: usize,
        ) {
            #[cfg(test)]
            ODD_COMPRESS_CALLS.set(ODD_COMPRESS_CALLS.get() + 1);
            debug_assert!(blocks >= 3 && !blocks.is_multiple_of(2));
            let prefix = blocks - 1;
            // SAFETY: the even prefix satisfies its kernel's preconditions.
            unsafe { $even(line1, line2, luma, $($plane,)+ prefix, stride) };
            let pixel = prefix * 4;
            let block = prefix * 16;
            super::format_conversion_x86::$even(
                &line1[block..], &line2[block..], &mut luma[pixel..],
                $(&mut $plane[prefix * $offset..],)+ 1, stride,
            );
        }
    };
}

odd_compress!(compress_uyvx_to_i420_odd, compress_uyvx_to_i420_rows, u_row: 2, v_row: 2);
odd_compress!(compress_uyvx_to_nv12_odd, compress_uyvx_to_nv12_rows, chroma_row: 4);
odd_compress!(convert_uyvx_to_i444_odd, convert_uyvx_to_i444_rows, u_row: 4, v_row: 4);

// ---- decompress row kernels ----

/// `_mm256_setr_epi32(0, 0, 1, 1, 2, 2, 3, 3)`: each pair's chroma in the
/// 32-bit lanes of its two pixels.
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn dup_pairs() -> __m256i {
    _mm256_setr_epi32(0, 0, 1, 1, 2, 2, 3, 3)
}

/// Expands one I420 output row: eight pixels (four pairs) per iteration.
///
/// # Safety
///
/// The CPU has AVX2, `luma` holds `2 * width_d2` bytes, `u_row` and
/// `v_row` hold `width_d2` bytes, and `out` holds `8 * width_d2` bytes.
#[target_feature(enable = "avx2")]
pub(crate) unsafe fn decompress_420_row(
    luma: &[u8],
    u_row: &[u8],
    v_row: &[u8],
    out: &mut [u8],
    width_d2: usize,
) {
    let blocks = width_d2 / 4;
    let (lum, u, v, o) = (
        luma.as_ptr(),
        u_row.as_ptr(),
        v_row.as_ptr(),
        out.as_mut_ptr(),
    );
    // SAFETY: AVX2 is enabled for this function's callers.
    let dup = unsafe { dup_pairs() };
    for i in 0..blocks {
        // SAFETY: the CPU has AVX2; block `i` covers pairs `4i..4i + 4`,
        // eight luma bytes, four U and four V bytes, and 32 output bytes,
        // all inside the rows the caller guarantees.
        unsafe {
            let l = _mm256_slli_epi32(
                _mm256_cvtepu8_epi32(_mm_loadl_epi64(lum.add(8 * i).cast())),
                16,
            );
            let u32_vec = _mm_cvtsi32_si128(core::ptr::read_unaligned(u.add(4 * i).cast::<i32>()));
            let v32_vec = _mm_cvtsi32_si128(core::ptr::read_unaligned(v.add(4 * i).cast::<i32>()));
            let pairs = _mm_cvtepu16_epi32(_mm_unpacklo_epi8(v32_vec, u32_vec));
            let chroma = _mm256_permutevar8x32_epi32(_mm256_broadcastsi128_si256(pairs), dup);
            _mm256_storeu_si256(o.add(32 * i).cast(), _mm256_or_si256(l, chroma));
        }
    }
    crate::format_conversion::decompress_420_row_scalar(
        &luma[8 * blocks..],
        &u_row[4 * blocks..],
        &v_row[4 * blocks..],
        &mut out[32 * blocks..],
        width_d2 - 4 * blocks,
    );
}

/// Expands one NV12 output row pair: the shared chroma row is widened,
/// duplicated and shifted once per block, then ORed with each luma row.
///
/// # Safety
///
/// The CPU has AVX2, `luma0` and `luma1` each hold `2 * width_d2` bytes,
/// `uv_row` holds `2 * width_d2` bytes, and `out0` and `out1` each hold
/// `8 * width_d2` bytes.
#[target_feature(enable = "avx2")]
pub(crate) unsafe fn decompress_nv12_row_pair(
    luma0: &[u8],
    luma1: &[u8],
    uv_row: &[u8],
    out0: &mut [u8],
    out1: &mut [u8],
    width_d2: usize,
) {
    let blocks = width_d2 / 4;
    let (lum0, lum1, uv) = (luma0.as_ptr(), luma1.as_ptr(), uv_row.as_ptr());
    let (o0, o1) = (out0.as_mut_ptr(), out1.as_mut_ptr());
    // SAFETY: AVX2 is enabled for this function's callers.
    let dup = unsafe { dup_pairs() };
    for i in 0..blocks {
        // SAFETY: the CPU has AVX2; block `i` covers pairs `4i..4i + 4`,
        // eight luma bytes per row, four `u16` U/V pairs and 32 output bytes
        // per row, all inside the rows the caller guarantees.
        unsafe {
            let pairs = _mm_cvtepu16_epi32(_mm_loadl_epi64(uv.add(8 * i).cast()));
            let chroma = _mm256_slli_epi32(
                _mm256_permutevar8x32_epi32(_mm256_broadcastsi128_si256(pairs), dup),
                8,
            );
            let l0 = _mm256_cvtepu8_epi32(_mm_loadl_epi64(lum0.add(8 * i).cast()));
            let l1 = _mm256_cvtepu8_epi32(_mm_loadl_epi64(lum1.add(8 * i).cast()));
            _mm256_storeu_si256(o0.add(32 * i).cast(), _mm256_or_si256(l0, chroma));
            _mm256_storeu_si256(o1.add(32 * i).cast(), _mm256_or_si256(l1, chroma));
        }
    }
    crate::format_conversion::decompress_nv12_row_pair_scalar(
        &luma0[8 * blocks..],
        &luma1[8 * blocks..],
        &uv_row[8 * blocks..],
        &mut out0[32 * blocks..],
        &mut out1[32 * blocks..],
        width_d2 - 4 * blocks,
    );
}

/// Expands one packed 4:2:2 output row: eight input words (sixteen pixels)
/// per iteration.
///
/// # Safety
///
/// The CPU has AVX2, `input` holds `4 * width_d2` bytes, and `out` holds
/// `8 * width_d2` bytes.
#[target_feature(enable = "avx2")]
pub(crate) unsafe fn decompress_422_row(
    input: &[u8],
    out: &mut [u8],
    width_d2: usize,
    leading_lum: bool,
) {
    let blocks = width_d2 / 8;
    let (src, o) = (input.as_ptr(), out.as_mut_ptr());
    // The duplicate keeps the word's first three bytes and takes the other
    // luma byte of the pair into the one that was replaced.
    let (keep, lum) = if leading_lum {
        (
            _mm256_set1_epi32(0xFFFF_FF00u32 as i32),
            _mm256_set1_epi32(0x0000_00FF),
        )
    } else {
        (
            _mm256_set1_epi32(0xFFFF_00FFu32 as i32),
            _mm256_set1_epi32(0x0000_FF00),
        )
    };
    for i in 0..blocks {
        // SAFETY: the CPU has AVX2; block `i` covers words `8i..8i + 8`, 32
        // input bytes and 64 output bytes, inside the rows the caller
        // guarantees.
        unsafe {
            let d = _mm256_loadu_si256(src.add(32 * i).cast());
            let dup = _mm256_or_si256(
                _mm256_and_si256(d, keep),
                _mm256_and_si256(_mm256_srli_epi32(d, 16), lum),
            );
            // Each word then its duplicate, in input order across both
            // 128-bit lanes.
            let lo = _mm256_unpacklo_epi32(d, dup);
            let hi = _mm256_unpackhi_epi32(d, dup);
            _mm256_storeu_si256(
                o.add(64 * i).cast(),
                _mm256_permute2x128_si256(lo, hi, 0x20),
            );
            _mm256_storeu_si256(
                o.add(64 * i + 32).cast(),
                _mm256_permute2x128_si256(lo, hi, 0x31),
            );
        }
    }
    crate::format_conversion::decompress_422_row_scalar(
        &input[32 * blocks..],
        &mut out[64 * blocks..],
        width_d2 - 8 * blocks,
        leading_lum,
    );
}
