//! The AArch64 NEON kernels for the pixel format conversions (#6576).
//!
//! NEON (`neon` target feature) is part of the AArch64 baseline, so no
//! runtime CPU feature detection is required. Every kernel preserves exact
//! byte-for-byte parity with the scalar/C reference:
//!
//! - The UYVX compress kernels use `vld4q_u8` to load and deinterleave 16
//!   UYVX pixels (4 blocks, 64 bytes) per iteration, computing the exact
//!   truncating 2x2 chroma average `(a + b + c + d) >> 2` via widening
//!   pairwise addition (`vpaddlq_u8` + `vpadalq_u8` + `vshrn_n_u16::<2>`),
//!   never rounding `vrhadd`. They require `blocks >= 4` and `stride >= 16`
//!   so the two output rows of a 4-block chunk never overlap; any trailing
//!   1..=3 blocks finish through the scalar block loop in exact per-block
//!   order.
//! - The three decompress kernels expand 16 pixels (8 chroma pairs) per
//!   iteration for I420 and NV12 via `vst4q_u8`, and 8 pixels (4 packed
//!   words) per iteration for 4:2:2 via `vzip1q_u32`/`vzip2q_u32` and
//!   unaligned `vst1q_u8` stores, finishing any tail via the scalar row.

#![allow(unsafe_code)] // NEON intrinsics, baseline on aarch64

use core::arch::aarch64::{
    uint8x8x2_t, uint8x16x4_t, vandq_u32, vcombine_u8, vdupq_n_u8, vdupq_n_u32, vld1_u8, vld1q_u8,
    vld2_u8, vld4q_u8, vorrq_u32, vpadalq_u8, vpaddlq_u8, vreinterpretq_u8_u32,
    vreinterpretq_u32_u8, vshrn_n_u16, vshrq_n_u32, vst1_u8, vst1q_u8, vst2_u8, vst4q_u8,
    vzip1q_u8, vzip1q_u32, vzip2q_u32,
};

/// Exact truncating 2x2 average `(a + b + c + d) >> 2` of two 16-byte rows,
/// producing eight averaged chroma bytes.
#[inline(always)]
fn avg_2x2(
    row1: core::arch::aarch64::uint8x16_t,
    row2: core::arch::aarch64::uint8x16_t,
) -> core::arch::aarch64::uint8x8_t {
    // SAFETY: NEON is mandatory on AArch64. Max lane sum is 4 * 255 = 1020,
    // which fits in u16 without overflow.
    unsafe {
        let sum = vpadalq_u8(vpaddlq_u8(row1), row2);
        vshrn_n_u16::<2>(sum)
    }
}

/// Packs one pair of UYVX rows into luma and the two I420 chroma rows.
///
/// # Safety
/// `blocks >= 4`, `lum_stride >= 16` (so row 1 and row 2 of a 16-pixel chunk
/// do not overlap), `line1` and `line2` hold `blocks * 16` bytes, `luma`
/// holds `lum_stride + blocks * 4` bytes, and `u_row`/`v_row` hold
/// `blocks * 2` bytes.
pub(crate) unsafe fn compress_uyvx_to_i420_rows(
    line1: &[u8],
    line2: &[u8],
    luma: &mut [u8],
    u_row: &mut [u8],
    v_row: &mut [u8],
    blocks: usize,
    lum_stride: usize,
) {
    debug_assert!(blocks >= 4);
    debug_assert!(lum_stride >= 16);
    let chunks = blocks / 4;
    let done = chunks * 4;
    let (s1, s2) = (line1.as_ptr(), line2.as_ptr());
    let (lum, u_ptr, v_ptr) = (luma.as_mut_ptr(), u_row.as_mut_ptr(), v_row.as_mut_ptr());
    for chunk in 0..chunks {
        let i = chunk * 4;
        let (pixel, block) = (i * 4, i * 16);
        // SAFETY: `blocks >= done` guarantees all input and output ranges;
        // `lum_stride >= 16` guarantees row1 and row2 of this chunk do not
        // overlap.
        unsafe {
            let p1 = vld4q_u8(s1.add(block));
            let p2 = vld4q_u8(s2.add(block));
            vst1q_u8(lum.add(pixel), p1.1);
            vst1q_u8(lum.add(lum_stride + pixel), p2.1);
            vst1_u8(u_ptr.add(i * 2), avg_2x2(p1.0, p2.0));
            vst1_u8(v_ptr.add(i * 2), avg_2x2(p1.2, p2.2));
        }
    }
    let rem = blocks - done;
    if rem > 0 {
        crate::format_conversion::compress_uyvx_to_i420_scalar(
            &line1[done * 16..],
            &line2[done * 16..],
            &mut luma[done * 4..],
            &mut u_row[done * 2..],
            &mut v_row[done * 2..],
            rem,
            lum_stride,
        );
    }
}

/// Packs one pair of UYVX rows into luma and the interleaved NV12 row.
///
/// # Safety
/// Same as [`compress_uyvx_to_i420_rows`], with `chroma_row` holding
/// `blocks * 4` bytes.
pub(crate) unsafe fn compress_uyvx_to_nv12_rows(
    line1: &[u8],
    line2: &[u8],
    luma: &mut [u8],
    chroma_row: &mut [u8],
    blocks: usize,
    lum_stride: usize,
) {
    debug_assert!(blocks >= 4);
    debug_assert!(lum_stride >= 16);
    let chunks = blocks / 4;
    let done = chunks * 4;
    let (s1, s2) = (line1.as_ptr(), line2.as_ptr());
    let (lum, chroma) = (luma.as_mut_ptr(), chroma_row.as_mut_ptr());
    for chunk in 0..chunks {
        let i = chunk * 4;
        let (pixel, block) = (i * 4, i * 16);
        // SAFETY: `blocks >= done` guarantees all input and output ranges;
        // `lum_stride >= 16` guarantees row1 and row2 of this chunk do not
        // overlap.
        unsafe {
            let p1 = vld4q_u8(s1.add(block));
            let p2 = vld4q_u8(s2.add(block));
            vst1q_u8(lum.add(pixel), p1.1);
            vst1q_u8(lum.add(lum_stride + pixel), p2.1);
            let uv = uint8x8x2_t(avg_2x2(p1.0, p2.0), avg_2x2(p1.2, p2.2));
            vst2_u8(chroma.add(pixel), uv);
        }
    }
    let rem = blocks - done;
    if rem > 0 {
        crate::format_conversion::compress_uyvx_to_nv12_scalar(
            &line1[done * 16..],
            &line2[done * 16..],
            &mut luma[done * 4..],
            &mut chroma_row[done * 4..],
            rem,
            lum_stride,
        );
    }
}

/// Splits one pair of UYVX rows into full-size luma, U and V rows.
///
/// # Safety
/// Same as [`compress_uyvx_to_i420_rows`], with `luma`, `u_row`, and `v_row`
/// each holding `stride + blocks * 4` bytes and `stride >= 16`.
pub(crate) unsafe fn convert_uyvx_to_i444_rows(
    line1: &[u8],
    line2: &[u8],
    luma: &mut [u8],
    u_row: &mut [u8],
    v_row: &mut [u8],
    blocks: usize,
    stride: usize,
) {
    debug_assert!(blocks >= 4);
    debug_assert!(stride >= 16);
    let chunks = blocks / 4;
    let done = chunks * 4;
    let (s1, s2) = (line1.as_ptr(), line2.as_ptr());
    let (lum, u_ptr, v_ptr) = (luma.as_mut_ptr(), u_row.as_mut_ptr(), v_row.as_mut_ptr());
    for chunk in 0..chunks {
        let i = chunk * 4;
        let (pixel, block) = (i * 4, i * 16);
        // SAFETY: `blocks >= done` guarantees all input and output ranges;
        // `stride >= 16` guarantees row1 and row2 of this chunk do not overlap.
        unsafe {
            let p1 = vld4q_u8(s1.add(block));
            let p2 = vld4q_u8(s2.add(block));
            vst1q_u8(lum.add(pixel), p1.1);
            vst1q_u8(lum.add(stride + pixel), p2.1);
            vst1q_u8(u_ptr.add(pixel), p1.0);
            vst1q_u8(u_ptr.add(stride + pixel), p2.0);
            vst1q_u8(v_ptr.add(pixel), p1.2);
            vst1q_u8(v_ptr.add(stride + pixel), p2.2);
        }
    }
    let rem = blocks - done;
    if rem > 0 {
        crate::format_conversion::convert_uyvx_to_i444_scalar(
            &line1[done * 16..],
            &line2[done * 16..],
            &mut luma[done * 4..],
            &mut u_row[done * 4..],
            &mut v_row[done * 4..],
            rem,
            stride,
        );
    }
}

// ---- decompress row kernels ----

/// Expands one I420 output row: 16 pixels (8 chroma pairs) per iteration.
///
/// Each little-endian `u32` pixel is `(luma << 16) | (u << 8) | v`, stored as
/// bytes `[v, u, y, 0]`.
///
/// # Safety
/// `luma` holds `2 * width_d2` bytes, `u_row` and `v_row` hold `width_d2`
/// bytes, and `out` holds `8 * width_d2` bytes.
pub(crate) unsafe fn decompress_420_row(
    luma: &[u8],
    u_row: &[u8],
    v_row: &[u8],
    out: &mut [u8],
    width_d2: usize,
) {
    let chunks = width_d2 / 8;
    let done = chunks * 8;
    let (lum, u_ptr, v_ptr, o) = (
        luma.as_ptr(),
        u_row.as_ptr(),
        v_row.as_ptr(),
        out.as_mut_ptr(),
    );
    // SAFETY: NEON is mandatory on AArch64.
    let zero = unsafe { vdupq_n_u8(0) };
    for i in 0..chunks {
        // SAFETY: chunk `i` covers pairs `8i..8i + 8`: 16 luma bytes, 8 U and
        // 8 V bytes, and 64 output bytes, all inside the slices guaranteed by
        // the caller.
        unsafe {
            let y = vld1q_u8(lum.add(16 * i));
            let u8 = vld1_u8(u_ptr.add(8 * i));
            let v8 = vld1_u8(v_ptr.add(8 * i));
            let u16 = vcombine_u8(u8, u8);
            let v16 = vcombine_u8(v8, v8);
            let u_dup = vzip1q_u8(u16, u16);
            let v_dup = vzip1q_u8(v16, v16);
            vst4q_u8(o.add(64 * i), uint8x16x4_t(v_dup, u_dup, y, zero));
        }
    }
    if done < width_d2 {
        crate::format_conversion::decompress_420_row_scalar(
            &luma[done * 2..],
            &u_row[done..],
            &v_row[done..],
            &mut out[done * 8..],
            width_d2 - done,
        );
    }
}

/// Expands one NV12 output row: 16 pixels (8 chroma pairs) per iteration.
///
/// Each little-endian `u32` pixel is `luma | (uv_u16 << 8)`, stored as bytes
/// `[y, u, v, 0]`.
///
/// # Safety
/// `luma` and `uv_row` hold `2 * width_d2` bytes, and `out` holds
/// `8 * width_d2` bytes.
pub(crate) unsafe fn decompress_nv12_row(
    luma: &[u8],
    uv_row: &[u8],
    out: &mut [u8],
    width_d2: usize,
) {
    let chunks = width_d2 / 8;
    let done = chunks * 8;
    let (lum, uv_ptr, o) = (luma.as_ptr(), uv_row.as_ptr(), out.as_mut_ptr());
    // SAFETY: NEON is mandatory on AArch64.
    let zero = unsafe { vdupq_n_u8(0) };
    for i in 0..chunks {
        // SAFETY: chunk `i` covers pairs `8i..8i + 8`: 16 luma bytes, 16 UV
        // bytes, and 64 output bytes, all inside the caller's slices.
        unsafe {
            let y = vld1q_u8(lum.add(16 * i));
            let uv = vld2_u8(uv_ptr.add(16 * i));
            let u16 = vcombine_u8(uv.0, uv.0);
            let v16 = vcombine_u8(uv.1, uv.1);
            let u_dup = vzip1q_u8(u16, u16);
            let v_dup = vzip1q_u8(v16, v16);
            vst4q_u8(o.add(64 * i), uint8x16x4_t(y, u_dup, v_dup, zero));
        }
    }
    if done < width_d2 {
        crate::format_conversion::decompress_nv12_row_scalar(
            &luma[done * 2..],
            &uv_row[done * 2..],
            &mut out[done * 8..],
            width_d2 - done,
        );
    }
}

/// Expands one NV12 output row pair (#7060): both rows share `uv_row`, so
/// each row runs through [`decompress_nv12_row`].
///
/// # Safety
/// `luma0`, `luma1` and `uv_row` hold `2 * width_d2` bytes, and `out0` and
/// `out1` hold `8 * width_d2` bytes.
pub(crate) unsafe fn decompress_nv12_row_pair(
    luma0: &[u8],
    luma1: &[u8],
    uv_row: &[u8],
    out0: &mut [u8],
    out1: &mut [u8],
    width_d2: usize,
) {
    // SAFETY: the caller guarantees both rows cover `width_d2` pairs.
    unsafe {
        decompress_nv12_row(luma0, uv_row, out0, width_d2);
        decompress_nv12_row(luma1, uv_row, out1, width_d2);
    }
}

/// Expands one packed 4:2:2 output row: 4 input words (8 pixels) per
/// iteration, using byte-aligned loads/stores so arbitrary slice alignments
/// are sound.
///
/// # Safety
/// `input` holds `4 * width_d2` bytes and `out` holds `8 * width_d2` bytes.
pub(crate) unsafe fn decompress_422_row(
    input: &[u8],
    out: &mut [u8],
    width_d2: usize,
    leading_lum: bool,
) {
    let chunks = width_d2 / 4;
    let done = chunks * 4;
    let (src, o) = (input.as_ptr(), out.as_mut_ptr());
    // SAFETY: NEON is mandatory on AArch64.
    let (keep, lum) = unsafe {
        if leading_lum {
            (vdupq_n_u32(0xFFFF_FF00), vdupq_n_u32(0x0000_00FF))
        } else {
            (vdupq_n_u32(0xFFFF_00FF), vdupq_n_u32(0x0000_FF00))
        }
    };
    for i in 0..chunks {
        // SAFETY: chunk `i` covers words `4i..4i + 4`: 16 input bytes and 32
        // output bytes; `vld1q_u8`/`vst1q_u8` accept any byte alignment.
        unsafe {
            let d = vreinterpretq_u32_u8(vld1q_u8(src.add(16 * i)));
            let dup = vorrq_u32(vandq_u32(d, keep), vandq_u32(vshrq_n_u32::<16>(d), lum));
            let lo = vreinterpretq_u8_u32(vzip1q_u32(d, dup));
            let hi = vreinterpretq_u8_u32(vzip2q_u32(d, dup));
            vst1q_u8(o.add(32 * i), lo);
            vst1q_u8(o.add(32 * i + 16), hi);
        }
    }
    if done < width_d2 {
        crate::format_conversion::decompress_422_row_scalar(
            &input[done * 4..],
            &mut out[done * 8..],
            width_d2 - done,
            leading_lum,
        );
    }
}
