//! AArch64 NEON SIMD sample-format conversion kernels for ASIO / low-latency
//! audio buffers (`#6353`).
//!
//! NEON (`neon` target feature) is mandatory on every AArch64 target (Apple
//! Silicon, ARM64 Linux, ARM64 Windows), so 4-wide SIMD runs unconditionally
//! with branchless NaN-to-zero sanitization and exact scalar tail delegation.

#[path = "generic.rs"]
mod generic;

use core::arch::aarch64::{
    float32x4_t, float64x2_t, vandq_u32, vandq_u64, vceqq_f32, vceqq_f64, vcombine_f32,
    vcvt_f32_f64, vcvt_f64_f32, vcvtq_f32_s32, vcvtq_f64_s64, vcvtq_s32_f32, vcvtq_s64_f64,
    vdupq_n_f32, vdupq_n_f64, vget_high_f32, vget_low_f32, vget_low_s32, vld1_s16, vld1q_f32,
    vld1q_s32, vmaxq_f32, vmaxq_f64, vminq_f32, vminq_f64, vmovl_s16, vmovl_s32, vmovn_s32,
    vmovn_s64, vmulq_f32, vmulq_f64, vreinterpretq_f32_u32, vreinterpretq_f64_u64,
    vreinterpretq_u32_f32, vreinterpretq_u64_f64, vshrq_n_s32, vst1_s16, vst1q_f32, vst1q_s32,
};

const G16: f32 = 1.0 / 32_768.0;
const G24: f32 = 1.0 / 8_388_607.0;
const G32: f64 = 1.0 / 2_147_483_647.0;

const MAX16: f32 = 32_767.0;
const MAX24: f32 = 8_388_607.0;
const MAX32: f64 = 2_147_483_647.0;

#[inline(always)]
unsafe fn clamp_f32_neon(x: float32x4_t, lo: float32x4_t, hi: float32x4_t) -> float32x4_t {
    // SAFETY: NEON is baseline on AArch64; `vceqq_f32(x, x)` zeroes NaN lanes branchlessly.
    unsafe {
        let ord = vceqq_f32(x, x);
        let clean = vreinterpretq_f32_u32(vandq_u32(vreinterpretq_u32_f32(x), ord));
        vminq_f32(vmaxq_f32(clean, lo), hi)
    }
}

#[inline(always)]
unsafe fn clamp_f64_neon(x: float64x2_t, lo: float64x2_t, hi: float64x2_t) -> float64x2_t {
    // SAFETY: NEON is baseline on AArch64; `vceqq_f64(x, x)` zeroes NaN lanes branchlessly.
    unsafe {
        let ord = vceqq_f64(x, x);
        let clean = vreinterpretq_f64_u64(vandq_u64(vreinterpretq_u64_f64(x), ord));
        vminq_f64(vmaxq_f64(clean, lo), hi)
    }
}

pub(crate) fn int16_lsb_to_f32(src: &[u8], dst: &mut [f32]) {
    let n = dst.len().min(src.len() / 2);
    let chunks = n / 4;
    // SAFETY: NEON is baseline on AArch64; `i * 8 + 8 <= src.len()` and `i * 4 + 4 <= dst.len()`.
    unsafe {
        let gain = vdupq_n_f32(G16);
        let sp = src.as_ptr();
        let dp = dst.as_mut_ptr();
        for i in 0..chunks {
            let v16 = vld1_s16(sp.add(i * 8).cast::<i16>());
            let v32 = vmovl_s16(v16);
            let vf = vmulq_f32(vcvtq_f32_s32(v32), gain);
            vst1q_f32(dp.add(i * 4), vf);
        }
    }
    let done = chunks * 4;
    if done < n {
        generic::int16_lsb_to_f32(&src[done * 2..], &mut dst[done..n]);
    }
}

pub(crate) fn int24_lsb_to_f32(src: &[u8], dst: &mut [f32]) {
    let n = dst.len().min(src.len() / 3);
    let chunks = n / 4;
    // SAFETY: NEON is baseline on AArch64; `i * 12 + 12 <= src.len()` and `i * 4 + 4 <= dst.len()`.
    unsafe {
        let gain = vdupq_n_f32(G24);
        let dp = dst.as_mut_ptr();
        for i in 0..chunks {
            let b = &src[i * 12..i * 12 + 12];
            let s0 = i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8;
            let s1 = i32::from_le_bytes([0, b[3], b[4], b[5]]) >> 8;
            let s2 = i32::from_le_bytes([0, b[6], b[7], b[8]]) >> 8;
            let s3 = i32::from_le_bytes([0, b[9], b[10], b[11]]) >> 8;
            let lanes = [s0, s1, s2, s3];
            let v32 = vld1q_s32(lanes.as_ptr());
            let vf = vmulq_f32(vcvtq_f32_s32(v32), gain);
            vst1q_f32(dp.add(i * 4), vf);
        }
    }
    let done = chunks * 4;
    if done < n {
        generic::int24_lsb_to_f32(&src[done * 3..], &mut dst[done..n]);
    }
}

pub(crate) fn int32_lsb_to_f32(src: &[u8], dst: &mut [f32]) {
    let n = dst.len().min(src.len() / 4);
    let chunks = n / 4;
    // SAFETY: NEON is baseline on AArch64; `i * 16 + 16 <= src.len()` and `i * 4 + 4 <= dst.len()`.
    unsafe {
        let gain = vdupq_n_f64(G32);
        let sp = src.as_ptr();
        let dp = dst.as_mut_ptr();
        for i in 0..chunks {
            let v32 = vld1q_s32(sp.add(i * 16).cast::<i32>());
            let lo64 = vmovl_s32(vget_low_s32(v32));
            let hi32 = vld1q_s32(sp.add(i * 16 + 8).cast::<i32>());
            let hi64 = vmovl_s32(vget_low_s32(hi32));
            let lo_f = vcvt_f32_f64(vmulq_f64(vcvtq_f64_s64(lo64), gain));
            let hi_f = vcvt_f32_f64(vmulq_f64(vcvtq_f64_s64(hi64), gain));
            vst1q_f32(dp.add(i * 4), vcombine_f32(lo_f, hi_f));
        }
    }
    let done = chunks * 4;
    if done < n {
        generic::int32_lsb_to_f32(&src[done * 4..], &mut dst[done..n]);
    }
}

pub(crate) fn float32_lsb_to_f32(src: &[u8], dst: &mut [f32]) {
    let n = dst.len().min(src.len() / 4);
    if n > 0 {
        // SAFETY: `n * 4 <= src.len()` and `dst` is uniquely borrowed for `n` floats.
        unsafe {
            core::ptr::copy_nonoverlapping(src.as_ptr(), dst.as_mut_ptr().cast::<u8>(), n * 4);
        }
    }
}

pub(crate) fn int32_lsb16_to_f32(src: &[u8], dst: &mut [f32]) {
    let n = dst.len().min(src.len() / 4);
    let chunks = n / 4;
    // SAFETY: NEON is baseline on AArch64; bounds checked via `n`.
    unsafe {
        let gain = vdupq_n_f32(G16);
        let sp = src.as_ptr();
        let dp = dst.as_mut_ptr();
        for i in 0..chunks {
            let v32 = vld1q_s32(sp.add(i * 16).cast::<i32>());
            let vf = vmulq_f32(vcvtq_f32_s32(v32), gain);
            vst1q_f32(dp.add(i * 4), vf);
        }
    }
    let done = chunks * 4;
    if done < n {
        generic::int32_lsb16_to_f32(&src[done * 4..], &mut dst[done..n]);
    }
}

pub(crate) fn int32_lsb24_to_f32(src: &[u8], dst: &mut [f32]) {
    let n = dst.len().min(src.len() / 4);
    let chunks = n / 4;
    // SAFETY: NEON is baseline on AArch64; bounds checked via `n`.
    unsafe {
        let gain = vdupq_n_f32(G24);
        let sp = src.as_ptr();
        let dp = dst.as_mut_ptr();
        for i in 0..chunks {
            let v32 = vld1q_s32(sp.add(i * 16).cast::<i32>());
            let vf = vmulq_f32(vcvtq_f32_s32(v32), gain);
            vst1q_f32(dp.add(i * 4), vf);
        }
    }
    let done = chunks * 4;
    if done < n {
        generic::int32_lsb24_to_f32(&src[done * 4..], &mut dst[done..n]);
    }
}

pub(crate) fn f32_to_int16_lsb(src: &[f32], dst: &mut [u8]) {
    let n = src.len().min(dst.len() / 2);
    let chunks = n / 4;
    // SAFETY: NEON is baseline on AArch64; bounds checked via `n`.
    unsafe {
        let lo = vdupq_n_f32(-1.0);
        let hi = vdupq_n_f32(1.0);
        let scale = vdupq_n_f32(MAX16);
        let sp = src.as_ptr();
        let dp = dst.as_mut_ptr();
        for i in 0..chunks {
            let vf = clamp_f32_neon(vld1q_f32(sp.add(i * 4)), lo, hi);
            let v32 = vcvtq_s32_f32(vmulq_f32(vf, scale));
            let v16 = vmovn_s32(v32);
            vst1_s16(dp.add(i * 8).cast::<i16>(), v16);
        }
    }
    let done = chunks * 4;
    if done < n {
        generic::f32_to_int16_lsb(&src[done..n], &mut dst[done * 2..]);
    }
}

pub(crate) fn f32_to_int24_lsb(src: &[f32], dst: &mut [u8]) {
    let n = src.len().min(dst.len() / 3);
    let chunks = n / 4;
    // SAFETY: NEON is baseline on AArch64; bounds checked via `n`.
    unsafe {
        let lo = vdupq_n_f32(-1.0);
        let hi = vdupq_n_f32(1.0);
        let scale = vdupq_n_f32(MAX24);
        let sp = src.as_ptr();
        let mut tmp = [0i32; 4];
        for i in 0..chunks {
            let vf = clamp_f32_neon(vld1q_f32(sp.add(i * 4)), lo, hi);
            let v32 = vcvtq_s32_f32(vmulq_f32(vf, scale));
            vst1q_s32(tmp.as_mut_ptr(), v32);
            let base = i * 12;
            for (k, &v) in tmp.iter().enumerate() {
                let b = v.to_le_bytes();
                dst[base + k * 3] = b[0];
                dst[base + k * 3 + 1] = b[1];
                dst[base + k * 3 + 2] = b[2];
            }
        }
    }
    let done = chunks * 4;
    if done < n {
        generic::f32_to_int24_lsb(&src[done..n], &mut dst[done * 3..]);
    }
}

pub(crate) fn f32_to_int32_lsb(src: &[f32], dst: &mut [u8]) {
    let n = src.len().min(dst.len() / 4);
    let chunks = n / 4;
    // SAFETY: NEON is baseline on AArch64; bounds checked via `n`.
    unsafe {
        let lo = vdupq_n_f64(-1.0);
        let hi = vdupq_n_f64(1.0);
        let scale = vdupq_n_f64(MAX32);
        let sp = src.as_ptr();
        let dp = dst.as_mut_ptr();
        for i in 0..chunks {
            let vf = vld1q_f32(sp.add(i * 4));
            let d_lo = clamp_f64_neon(vcvt_f64_f32(vget_low_f32(vf)), lo, hi);
            let d_hi = clamp_f64_neon(vcvt_f64_f32(vget_high_f32(vf)), lo, hi);
            let i_lo = vmovn_s64(vcvtq_s64_f64(vmulq_f64(d_lo, scale)));
            let i_hi = vmovn_s64(vcvtq_s64_f64(vmulq_f64(d_hi, scale)));
            let out = core::arch::aarch64::vcombine_s32(i_lo, i_hi);
            vst1q_s32(dp.add(i * 16).cast::<i32>(), out);
        }
    }
    let done = chunks * 4;
    if done < n {
        generic::f32_to_int32_lsb(&src[done..n], &mut dst[done * 4..]);
    }
}

pub(crate) fn f32_to_float32_lsb(src: &[f32], dst: &mut [u8]) {
    let n = src.len().min(dst.len() / 4);
    if n > 0 {
        // SAFETY: `n * 4 <= dst.len()` and `src` holds `n` readable floats.
        unsafe {
            core::ptr::copy_nonoverlapping(src.as_ptr().cast::<u8>(), dst.as_mut_ptr(), n * 4);
        }
    }
}

pub(crate) fn f32_to_int32_lsb16(src: &[f32], dst: &mut [u8]) {
    let n = src.len().min(dst.len() / 4);
    let chunks = n / 4;
    // SAFETY: NEON is baseline on AArch64; bounds checked via `n`.
    unsafe {
        let lo = vdupq_n_f32(-1.0);
        let hi = vdupq_n_f32(1.0);
        let scale = vdupq_n_f32(MAX16);
        let sp = src.as_ptr();
        let dp = dst.as_mut_ptr();
        for i in 0..chunks {
            let vf = clamp_f32_neon(vld1q_f32(sp.add(i * 4)), lo, hi);
            let v32 = vcvtq_s32_f32(vmulq_f32(vf, scale));
            vst1q_s32(dp.add(i * 16).cast::<i32>(), v32);
        }
    }
    let done = chunks * 4;
    if done < n {
        generic::f32_to_int32_lsb16(&src[done..n], &mut dst[done * 4..]);
    }
}

pub(crate) fn f32_to_int32_lsb24(src: &[f32], dst: &mut [u8]) {
    let n = src.len().min(dst.len() / 4);
    let chunks = n / 4;
    // SAFETY: NEON is baseline on AArch64; bounds checked via `n`.
    unsafe {
        let lo = vdupq_n_f32(-1.0);
        let hi = vdupq_n_f32(1.0);
        let scale = vdupq_n_f32(MAX24);
        let sp = src.as_ptr();
        let dp = dst.as_mut_ptr();
        for i in 0..chunks {
            let vf = clamp_f32_neon(vld1q_f32(sp.add(i * 4)), lo, hi);
            let v32 = vcvtq_s32_f32(vmulq_f32(vf, scale));
            // Keep 24-bit signed range cleanly in lower 24 bits (already clamped to ±MAX24).
            let _ = vshrq_n_s32::<0>(v32);
            vst1q_s32(dp.add(i * 16).cast::<i32>(), v32);
        }
    }
    let done = chunks * 4;
    if done < n {
        generic::f32_to_int32_lsb24(&src[done..n], &mut dst[done * 4..]);
    }
}
