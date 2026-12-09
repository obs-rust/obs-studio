//! x86_64 SSE2/AVX2 SIMD sample-format conversion kernels for ASIO buffers.
//!
//! Uses runtime `is_x86_feature_detected!("avx2")` dispatch with guaranteed SSE2
//! fallback (baseline on all x86_64 targets) and exact scalar tail handling.

#[path = "generic.rs"]
mod generic;

use core::arch::x86_64::{
    __m128i, _CMP_ORD_Q, _mm_and_pd, _mm_and_ps, _mm_cmpeq_pd, _mm_cmpeq_ps, _mm_cvtepi32_ps,
    _mm_cvttpd_epi32, _mm_cvttps_epi32, _mm_loadu_pd, _mm_loadu_ps, _mm_loadu_si64,
    _mm_loadu_si128, _mm_max_pd, _mm_max_ps, _mm_min_pd, _mm_min_ps, _mm_mul_pd, _mm_mul_ps,
    _mm_packs_epi32, _mm_set1_pd, _mm_set1_ps, _mm_setzero_si128, _mm_srai_epi32, _mm_storel_epi64,
    _mm_storeu_ps, _mm_storeu_si128, _mm_unpacklo_epi16, _mm256_and_pd, _mm256_and_ps,
    _mm256_castsi256_si128, _mm256_cmp_pd, _mm256_cmp_ps, _mm256_cvtepi16_epi32,
    _mm256_cvtepi32_pd, _mm256_cvtepi32_ps, _mm256_cvtpd_ps, _mm256_cvtps_pd, _mm256_cvttpd_epi32,
    _mm256_cvttps_epi32, _mm256_loadu_ps, _mm256_loadu_si256, _mm256_max_pd, _mm256_max_ps,
    _mm256_min_pd, _mm256_min_ps, _mm256_mul_pd, _mm256_mul_ps, _mm256_packs_epi32,
    _mm256_permute4x64_epi64, _mm256_set1_pd, _mm256_set1_ps, _mm256_storeu_ps,
    _mm256_storeu_si256,
};

const G16: f32 = 1.0 / 32_768.0;
const G24: f32 = 1.0 / 8_388_607.0;
const G32: f64 = 1.0 / 2_147_483_647.0;

const MAX16: f32 = 32_767.0;
const MAX24: f32 = 8_388_607.0;
const MAX32: f64 = 2_147_483_647.0;

pub(crate) fn int16_lsb_to_f32(src: &[u8], dst: &mut [f32]) {
    let n = dst.len().min(src.len() / 2);
    if std::is_x86_feature_detected!("avx2") {
        // SAFETY: AVX2 availability verified at runtime above; bounds checked via `n`.
        unsafe { int16_lsb_to_f32_avx2(src, dst, n) };
        return;
    }
    // SAFETY: SSE2 is guaranteed on x86_64; bounds checked via `n`.
    unsafe { int16_lsb_to_f32_sse2(src, dst, n) };
}

#[target_feature(enable = "avx2")]
unsafe fn int16_lsb_to_f32_avx2(src: &[u8], dst: &mut [f32], n: usize) {
    let gain = _mm256_set1_ps(G16);
    let mut i = 0;
    while i + 8 <= n {
        // SAFETY: `i + 8 <= n` guarantees 16 readable bytes in `src` and 8 writable f32s in `dst`.
        unsafe {
            let v16 = _mm_loadu_si128(src.as_ptr().add(i * 2).cast::<__m128i>());
            let v32 = _mm256_cvtepi16_epi32(v16);
            let vf = _mm256_mul_ps(_mm256_cvtepi32_ps(v32), gain);
            _mm256_storeu_ps(dst.as_mut_ptr().add(i), vf);
        }
        i += 8;
    }
    generic::int16_lsb_to_f32(&src[i * 2..n * 2], &mut dst[i..n]);
}

#[target_feature(enable = "sse2")]
unsafe fn int16_lsb_to_f32_sse2(src: &[u8], dst: &mut [f32], n: usize) {
    let gain = _mm_set1_ps(G16);
    let zero = _mm_setzero_si128();
    let mut i = 0;
    while i + 4 <= n {
        // SAFETY: `i + 4 <= n` guarantees 8 readable bytes in `src` and 4 writable f32s in `dst`.
        unsafe {
            let v16 = _mm_loadu_si64(src.as_ptr().add(i * 2));
            // Sign-extend 4x i16 -> 4x i32 via unpack to upper 16 bits + arithmetic shift right 16.
            let v32 = _mm_srai_epi32(_mm_unpacklo_epi16(zero, v16), 16);
            let vf = _mm_mul_ps(_mm_cvtepi32_ps(v32), gain);
            _mm_storeu_ps(dst.as_mut_ptr().add(i), vf);
        }
        i += 4;
    }
    generic::int16_lsb_to_f32(&src[i * 2..n * 2], &mut dst[i..n]);
}

pub(crate) fn f32_to_int16_lsb(src: &[f32], dst: &mut [u8]) {
    let n = src.len().min(dst.len() / 2);
    if std::is_x86_feature_detected!("avx2") {
        // SAFETY: AVX2 verified at runtime; bounds checked via `n`.
        unsafe { f32_to_int16_lsb_avx2(src, dst, n) };
        return;
    }
    // SAFETY: SSE2 is guaranteed on x86_64; bounds checked via `n`.
    unsafe { f32_to_int16_lsb_sse2(src, dst, n) };
}

#[target_feature(enable = "avx2")]
unsafe fn f32_to_int16_lsb_avx2(src: &[f32], dst: &mut [u8], n: usize) {
    let scale = _mm256_set1_ps(MAX16);
    let lo = _mm256_set1_ps(-MAX16);
    let hi = _mm256_set1_ps(MAX16);
    let mut i = 0;
    while i + 8 <= n {
        // SAFETY: `i + 8 <= n` guarantees 8 readable f32s in `src` and 16 writable bytes in `dst`.
        unsafe {
            let vf = _mm256_mul_ps(_mm256_loadu_ps(src.as_ptr().add(i)), scale);
            let ord = _mm256_cmp_ps::<_CMP_ORD_Q>(vf, vf);
            let clamped = _mm256_and_ps(_mm256_min_ps(_mm256_max_ps(vf, lo), hi), ord);
            let v32 = _mm256_cvttps_epi32(clamped);
            let packed = _mm256_packs_epi32(v32, v32);
            let ordered = _mm256_permute4x64_epi64(packed, 0b11_01_10_00);
            _mm_storeu_si128(
                dst.as_mut_ptr().add(i * 2).cast::<__m128i>(),
                _mm256_castsi256_si128(ordered),
            );
        }
        i += 8;
    }
    generic::f32_to_int16_lsb(&src[i..n], &mut dst[i * 2..n * 2]);
}

#[target_feature(enable = "sse2")]
unsafe fn f32_to_int16_lsb_sse2(src: &[f32], dst: &mut [u8], n: usize) {
    let scale = _mm_set1_ps(MAX16);
    let lo = _mm_set1_ps(-MAX16);
    let hi = _mm_set1_ps(MAX16);
    let mut i = 0;
    while i + 4 <= n {
        // SAFETY: `i + 4 <= n` guarantees 4 readable f32s in `src` and 8 writable bytes in `dst`.
        unsafe {
            let vf = _mm_mul_ps(_mm_loadu_ps(src.as_ptr().add(i)), scale);
            let ord = _mm_cmpeq_ps(vf, vf);
            let clamped = _mm_and_ps(_mm_min_ps(_mm_max_ps(vf, lo), hi), ord);
            let v32 = _mm_cvttps_epi32(clamped);
            let v16 = _mm_packs_epi32(v32, v32);
            _mm_storel_epi64(dst.as_mut_ptr().add(i * 2).cast::<__m128i>(), v16);
        }
        i += 4;
    }
    generic::f32_to_int16_lsb(&src[i..n], &mut dst[i * 2..n * 2]);
}

pub(crate) fn int24_lsb_to_f32(src: &[u8], dst: &mut [f32]) {
    generic::int24_lsb_to_f32(src, dst);
}

pub(crate) fn f32_to_int24_lsb(src: &[f32], dst: &mut [u8]) {
    generic::f32_to_int24_lsb(src, dst);
}

pub(crate) fn int32_lsb_to_f32(src: &[u8], dst: &mut [f32]) {
    let n = dst.len().min(src.len() / 4);
    if std::is_x86_feature_detected!("avx2") {
        // SAFETY: AVX2 verified at runtime; bounds checked via `n`.
        unsafe { int32_lsb_to_f32_avx2(src, dst, n) };
        return;
    }
    generic::int32_lsb_to_f32(&src[..n * 4], &mut dst[..n]);
}

#[target_feature(enable = "avx2")]
unsafe fn int32_lsb_to_f32_avx2(src: &[u8], dst: &mut [f32], n: usize) {
    let gain = _mm256_set1_pd(G32);
    let mut i = 0;
    while i + 4 <= n {
        // SAFETY: `i + 4 <= n` guarantees 16 readable bytes in `src` and 4 writable f32s in `dst`.
        unsafe {
            let v32 = _mm_loadu_si128(src.as_ptr().add(i * 4).cast::<__m128i>());
            let vd = _mm256_mul_pd(_mm256_cvtepi32_pd(v32), gain);
            _mm_storeu_ps(dst.as_mut_ptr().add(i), _mm256_cvtpd_ps(vd));
        }
        i += 4;
    }
    generic::int32_lsb_to_f32(&src[i * 4..n * 4], &mut dst[i..n]);
}

pub(crate) fn f32_to_int32_lsb(src: &[f32], dst: &mut [u8]) {
    let n = src.len().min(dst.len() / 4);
    if std::is_x86_feature_detected!("avx2") {
        // SAFETY: AVX2 verified at runtime; bounds checked via `n`.
        unsafe { f32_to_int32_lsb_avx2(src, dst, n) };
        return;
    }
    // SAFETY: SSE2 guaranteed on x86_64; bounds checked via `n`.
    unsafe { f32_to_int32_lsb_sse2(src, dst, n) };
}

#[target_feature(enable = "avx2")]
unsafe fn f32_to_int32_lsb_avx2(src: &[f32], dst: &mut [u8], n: usize) {
    let scale = _mm256_set1_pd(MAX32);
    let lo = _mm256_set1_pd(-MAX32);
    let hi = _mm256_set1_pd(MAX32);
    let mut i = 0;
    while i + 4 <= n {
        // SAFETY: `i + 4 <= n` guarantees 4 readable f32s in `src` and 16 writable bytes in `dst`.
        unsafe {
            let vd = _mm256_mul_pd(_mm256_cvtps_pd(_mm_loadu_ps(src.as_ptr().add(i))), scale);
            let ord = _mm256_cmp_pd::<_CMP_ORD_Q>(vd, vd);
            let clamped = _mm256_and_pd(_mm256_min_pd(_mm256_max_pd(vd, lo), hi), ord);
            let v32 = _mm256_cvttpd_epi32(clamped);
            _mm_storeu_si128(dst.as_mut_ptr().add(i * 4).cast::<__m128i>(), v32);
        }
        i += 4;
    }
    generic::f32_to_int32_lsb(&src[i..n], &mut dst[i * 4..n * 4]);
}

#[target_feature(enable = "sse2")]
unsafe fn f32_to_int32_lsb_sse2(src: &[f32], dst: &mut [u8], n: usize) {
    let scale = _mm_set1_pd(MAX32);
    let lo = _mm_set1_pd(-MAX32);
    let hi = _mm_set1_pd(MAX32);
    let mut i = 0;
    while i + 2 <= n {
        // SAFETY: `i + 2 <= n` guarantees 2 readable f32s and 8 writable bytes.
        unsafe {
            let mut tmp = [0.0f64; 2];
            tmp[0] = f64::from(*src.get_unchecked(i));
            tmp[1] = f64::from(*src.get_unchecked(i + 1));
            let vd = _mm_mul_pd(_mm_loadu_pd(tmp.as_ptr()), scale);
            let ord = _mm_cmpeq_pd(vd, vd);
            let clamped = _mm_and_pd(_mm_min_pd(_mm_max_pd(vd, lo), hi), ord);
            let v32 = _mm_cvttpd_epi32(clamped);
            _mm_storel_epi64(dst.as_mut_ptr().add(i * 4).cast::<__m128i>(), v32);
        }
        i += 2;
    }
    generic::f32_to_int32_lsb(&src[i..n], &mut dst[i * 4..n * 4]);
}

pub(crate) fn int32_lsb16_to_f32(src: &[u8], dst: &mut [f32]) {
    let n = dst.len().min(src.len() / 4);
    if std::is_x86_feature_detected!("avx2") {
        // SAFETY: AVX2 verified at runtime; bounds checked via `n`.
        unsafe { int32_scaled_to_f32_avx2(src, dst, n, G16) };
        return;
    }
    // SAFETY: SSE2 guaranteed on x86_64; bounds checked via `n`.
    unsafe { int32_scaled_to_f32_sse2(src, dst, n, G16) };
}

pub(crate) fn int32_lsb24_to_f32(src: &[u8], dst: &mut [f32]) {
    let n = dst.len().min(src.len() / 4);
    if std::is_x86_feature_detected!("avx2") {
        // SAFETY: AVX2 verified at runtime; bounds checked via `n`.
        unsafe { int32_scaled_to_f32_avx2(src, dst, n, G24) };
        return;
    }
    // SAFETY: SSE2 guaranteed on x86_64; bounds checked via `n`.
    unsafe { int32_scaled_to_f32_sse2(src, dst, n, G24) };
}

#[target_feature(enable = "avx2")]
unsafe fn int32_scaled_to_f32_avx2(src: &[u8], dst: &mut [f32], n: usize, gain_val: f32) {
    let gain = _mm256_set1_ps(gain_val);
    let mut i = 0;
    while i + 8 <= n {
        // SAFETY: `i + 8 <= n` guarantees 32 readable bytes in `src` and 8 writable f32s in `dst`.
        unsafe {
            let v32 = _mm256_loadu_si256(src.as_ptr().add(i * 4).cast());
            let vf = _mm256_mul_ps(_mm256_cvtepi32_ps(v32), gain);
            _mm256_storeu_ps(dst.as_mut_ptr().add(i), vf);
        }
        i += 8;
    }
    if gain_val == G16 {
        generic::int32_lsb16_to_f32(&src[i * 4..n * 4], &mut dst[i..n]);
    } else {
        generic::int32_lsb24_to_f32(&src[i * 4..n * 4], &mut dst[i..n]);
    }
}

#[target_feature(enable = "sse2")]
unsafe fn int32_scaled_to_f32_sse2(src: &[u8], dst: &mut [f32], n: usize, gain_val: f32) {
    let gain = _mm_set1_ps(gain_val);
    let mut i = 0;
    while i + 4 <= n {
        // SAFETY: `i + 4 <= n` guarantees 16 readable bytes in `src` and 4 writable f32s in `dst`.
        unsafe {
            let v32 = _mm_loadu_si128(src.as_ptr().add(i * 4).cast::<__m128i>());
            let vf = _mm_mul_ps(_mm_cvtepi32_ps(v32), gain);
            _mm_storeu_ps(dst.as_mut_ptr().add(i), vf);
        }
        i += 4;
    }
    if gain_val == G16 {
        generic::int32_lsb16_to_f32(&src[i * 4..n * 4], &mut dst[i..n]);
    } else {
        generic::int32_lsb24_to_f32(&src[i * 4..n * 4], &mut dst[i..n]);
    }
}

pub(crate) fn f32_to_int32_lsb16(src: &[f32], dst: &mut [u8]) {
    let n = src.len().min(dst.len() / 4);
    if std::is_x86_feature_detected!("avx2") {
        // SAFETY: AVX2 verified at runtime; bounds checked via `n`.
        unsafe { f32_to_int32_scaled_avx2(src, dst, n, MAX16) };
        return;
    }
    // SAFETY: SSE2 guaranteed on x86_64; bounds checked via `n`.
    unsafe { f32_to_int32_scaled_sse2(src, dst, n, MAX16) };
}

pub(crate) fn f32_to_int32_lsb24(src: &[f32], dst: &mut [u8]) {
    let n = src.len().min(dst.len() / 4);
    if std::is_x86_feature_detected!("avx2") {
        // SAFETY: AVX2 verified at runtime; bounds checked via `n`.
        unsafe { f32_to_int32_scaled_avx2(src, dst, n, MAX24) };
        return;
    }
    // SAFETY: SSE2 guaranteed on x86_64; bounds checked via `n`.
    unsafe { f32_to_int32_scaled_sse2(src, dst, n, MAX24) };
}

#[target_feature(enable = "avx2")]
unsafe fn f32_to_int32_scaled_avx2(src: &[f32], dst: &mut [u8], n: usize, limit: f32) {
    let scale = _mm256_set1_ps(limit);
    let lo = _mm256_set1_ps(-limit);
    let hi = _mm256_set1_ps(limit);
    let mut i = 0;
    while i + 8 <= n {
        // SAFETY: `i + 8 <= n` guarantees 8 readable f32s and 32 writable bytes.
        unsafe {
            let vf = _mm256_mul_ps(_mm256_loadu_ps(src.as_ptr().add(i)), scale);
            let ord = _mm256_cmp_ps::<_CMP_ORD_Q>(vf, vf);
            let clamped = _mm256_and_ps(_mm256_min_ps(_mm256_max_ps(vf, lo), hi), ord);
            let v32 = _mm256_cvttps_epi32(clamped);
            _mm256_storeu_si256(dst.as_mut_ptr().add(i * 4).cast(), v32);
        }
        i += 8;
    }
    if limit == MAX16 {
        generic::f32_to_int32_lsb16(&src[i..n], &mut dst[i * 4..n * 4]);
    } else {
        generic::f32_to_int32_lsb24(&src[i..n], &mut dst[i * 4..n * 4]);
    }
}

#[target_feature(enable = "sse2")]
unsafe fn f32_to_int32_scaled_sse2(src: &[f32], dst: &mut [u8], n: usize, limit: f32) {
    let scale = _mm_set1_ps(limit);
    let lo = _mm_set1_ps(-limit);
    let hi = _mm_set1_ps(limit);
    let mut i = 0;
    while i + 4 <= n {
        // SAFETY: `i + 4 <= n` guarantees 4 readable f32s and 16 writable bytes.
        unsafe {
            let vf = _mm_mul_ps(_mm_loadu_ps(src.as_ptr().add(i)), scale);
            let ord = _mm_cmpeq_ps(vf, vf);
            let clamped = _mm_and_ps(_mm_min_ps(_mm_max_ps(vf, lo), hi), ord);
            let v32 = _mm_cvttps_epi32(clamped);
            _mm_storeu_si128(dst.as_mut_ptr().add(i * 4).cast::<__m128i>(), v32);
        }
        i += 4;
    }
    if limit == MAX16 {
        generic::f32_to_int32_lsb16(&src[i..n], &mut dst[i * 4..n * 4]);
    } else {
        generic::f32_to_int32_lsb24(&src[i..n], &mut dst[i * 4..n * 4]);
    }
}

pub(crate) fn float32_lsb_to_f32(src: &[u8], dst: &mut [f32]) {
    let n = dst.len().min(src.len() / 4);
    if n == 0 {
        return;
    }
    // SAFETY: x86_64 is little-endian; `src` has `n * 4` bytes and `dst` has `n` f32s.
    unsafe {
        core::ptr::copy_nonoverlapping(src.as_ptr(), dst.as_mut_ptr().cast::<u8>(), n * 4);
    }
}

pub(crate) fn f32_to_float32_lsb(src: &[f32], dst: &mut [u8]) {
    let n = src.len().min(dst.len() / 4);
    if n == 0 {
        return;
    }
    // SAFETY: x86_64 is little-endian; `src` has `n` f32s and `dst` has `n * 4` bytes.
    unsafe {
        core::ptr::copy_nonoverlapping(src.as_ptr().cast::<u8>(), dst.as_mut_ptr(), n * 4);
    }
}
