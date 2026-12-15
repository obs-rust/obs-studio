//! x86 / x86_64 runtime-dispatched 8-wide AVX2 audio DSP kernels for
//! `obs-source::volume_mul` and `obs-source::audio_input` (#6559, #6576).
//!
//! Runtime feature detection (`is_x86_feature_detected!("avx2")`) is hoisted
//! once per kernel entry point outside every sample/channel loop. Every
//! floating-point operation uses non-FMA IEEE-754 `vmulps`/`vaddps` (and
//! `mulps`/`addps` for 4-lane tails) with identical operand order to the scalar
//! loops, preserving bit-exact IEEE-754 parity including `-0.0`, subnormals,
//! infinities, and single-NaN payload propagation.
//!
//! Write-stream pointers are peeled to a 32-byte boundary before the unrolled
//! 256-bit loops so 16-byte-aligned heap buffers (e.g. `Vec<f32>` on glibc)
//! never incur 64-byte cache-line split stalls on AVX2 loads/stores.

#[cfg(target_arch = "x86")]
use core::arch::x86::{
    _mm_add_ps, _mm_loadu_ps, _mm_mul_ps, _mm_storeu_ps, _mm256_add_ps, _mm256_castps256_ps128,
    _mm256_load_ps, _mm256_loadu_ps, _mm256_mul_ps, _mm256_set1_ps, _mm256_store_ps,
    _mm256_storeu_ps,
};
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64::{
    _mm_add_ps, _mm_loadu_ps, _mm_mul_ps, _mm_storeu_ps, _mm256_add_ps, _mm256_castps256_ps128,
    _mm256_load_ps, _mm256_loadu_ps, _mm256_mul_ps, _mm256_set1_ps, _mm256_store_ps,
    _mm256_storeu_ps,
};

pub(crate) fn audio_simd_lanes() -> usize {
    if std::arch::is_x86_feature_detected!("avx2") {
        8
    } else if cfg!(target_arch = "x86_64") {
        4
    } else {
        1
    }
}

/// Number of `f32` elements to peel to reach a 32-byte boundary (0..=7).
#[inline(always)]
fn align32_peel(ptr: *const f32) -> usize {
    let misalign = (ptr as usize) & 31;
    if misalign == 0 {
        0
    } else {
        (32 - misalign) / 4
    }
}

/// 8-wide AVX2 (4x unrolled = 32 floats/iter) in-place scalar multiply.
///
/// # Safety
///
/// Caller must ensure the running CPU supports `avx2`.
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn mul_block_avx2_inner(out: &mut [f32], vol: f32) {
    let v = _mm256_set1_ps(vol);
    let mut ptr = out.as_mut_ptr();
    let mut rem = out.len();

    if rem >= 32 {
        let mut peel = align32_peel(ptr);
        if peel >= 4 {
            let v128 = _mm256_castps256_ps128(v);
            // SAFETY: `4 <= peel <= 7 < 32 <= rem` guarantees 4 valid `f32`s at `ptr`.
            unsafe {
                let a = _mm_loadu_ps(ptr);
                _mm_storeu_ps(ptr, _mm_mul_ps(a, v128));
                ptr = ptr.add(4);
            }
            peel -= 4;
            rem -= 4;
        }
        while peel > 0 {
            // SAFETY: `peel <= 3 < rem` guarantees `ptr` is valid within `out`.
            unsafe {
                *ptr *= vol;
                ptr = ptr.add(1);
            }
            peel -= 1;
            rem -= 1;
        }
        // `ptr` is now 32-byte aligned (`(ptr as usize) & 31 == 0`).
        while rem >= 32 {
            // SAFETY: `ptr` is 32-byte aligned and `rem >= 32` guarantees 32 valid `f32`s.
            unsafe {
                let a0 = _mm256_load_ps(ptr);
                let a1 = _mm256_load_ps(ptr.add(8));
                let a2 = _mm256_load_ps(ptr.add(16));
                let a3 = _mm256_load_ps(ptr.add(24));
                let r0 = _mm256_mul_ps(a0, v);
                let r1 = _mm256_mul_ps(a1, v);
                let r2 = _mm256_mul_ps(a2, v);
                let r3 = _mm256_mul_ps(a3, v);
                _mm256_store_ps(ptr, r0);
                _mm256_store_ps(ptr.add(8), r1);
                _mm256_store_ps(ptr.add(16), r2);
                _mm256_store_ps(ptr.add(24), r3);
                ptr = ptr.add(32);
            }
            rem -= 32;
        }
    }

    while rem >= 8 {
        // SAFETY: `rem >= 8` guarantees 8 readable and writable `f32` values at `ptr`.
        unsafe {
            let a = _mm256_loadu_ps(ptr);
            _mm256_storeu_ps(ptr, _mm256_mul_ps(a, v));
            ptr = ptr.add(8);
        }
        rem -= 8;
    }

    if rem >= 4 {
        let v128 = _mm256_castps256_ps128(v);
        // SAFETY: `rem >= 4` guarantees 4 readable and writable `f32` values at `ptr`.
        unsafe {
            let a = _mm_loadu_ps(ptr);
            _mm_storeu_ps(ptr, _mm_mul_ps(a, v128));
            ptr = ptr.add(4);
        }
        rem -= 4;
    }

    while rem > 0 {
        // SAFETY: `rem > 0` guarantees `ptr` points to a valid `f32` within `out`.
        unsafe {
            *ptr *= vol;
            ptr = ptr.add(1);
        }
        rem -= 1;
    }
}

#[target_feature(enable = "avx2")]
unsafe fn mul_block_avx2(out: &mut [f32], vol: f32) {
    // SAFETY: `avx2` is enabled on this function.
    unsafe { mul_block_avx2_inner(out, vol) };
}

pub(crate) fn mul_block(out: &mut [f32], vol: f32) {
    if std::arch::is_x86_feature_detected!("avx2") {
        // SAFETY: AVX2 availability verified at runtime above.
        unsafe { mul_block_avx2(out, vol) };
    } else {
        crate::volume_mul::mul_block_scalar(out, vol);
    }
}

/// 8-wide AVX2 (4x unrolled = 32 floats/iter) elementwise multiply `out[i] *= vol[i]`.
#[target_feature(enable = "avx2")]
unsafe fn mul_data_avx2(out: &mut [f32], vol: &[f32]) {
    let mut rem = out.len().min(vol.len());
    let mut op = out.as_mut_ptr();
    let mut vp = vol.as_ptr();

    if rem >= 32 {
        let mut peel = align32_peel(op);
        if peel >= 4 {
            // SAFETY: `4 <= peel <= 7 < 32 <= rem` guarantees 4 elements in both streams.
            unsafe {
                let a = _mm_loadu_ps(op);
                let v = _mm_loadu_ps(vp);
                _mm_storeu_ps(op, _mm_mul_ps(a, v));
                op = op.add(4);
                vp = vp.add(4);
            }
            peel -= 4;
            rem -= 4;
        }
        while peel > 0 {
            // SAFETY: `peel <= 3 < rem` guarantees valid elements at `op` and `vp`.
            unsafe {
                *op *= *vp;
                op = op.add(1);
                vp = vp.add(1);
            }
            peel -= 1;
            rem -= 1;
        }
        // `op` is now 32-byte aligned (`(op as usize) & 31 == 0`).
        while rem >= 32 {
            // SAFETY: `op` is 32-byte aligned and `rem >= 32` guarantees 32 elements in both streams.
            unsafe {
                let a0 = _mm256_load_ps(op);
                let a1 = _mm256_load_ps(op.add(8));
                let a2 = _mm256_load_ps(op.add(16));
                let a3 = _mm256_load_ps(op.add(24));
                let v0 = _mm256_loadu_ps(vp);
                let v1 = _mm256_loadu_ps(vp.add(8));
                let v2 = _mm256_loadu_ps(vp.add(16));
                let v3 = _mm256_loadu_ps(vp.add(24));
                _mm256_store_ps(op, _mm256_mul_ps(a0, v0));
                _mm256_store_ps(op.add(8), _mm256_mul_ps(a1, v1));
                _mm256_store_ps(op.add(16), _mm256_mul_ps(a2, v2));
                _mm256_store_ps(op.add(24), _mm256_mul_ps(a3, v3));
                op = op.add(32);
                vp = vp.add(32);
            }
            rem -= 32;
        }
    }

    while rem >= 8 {
        // SAFETY: `rem >= 8` guarantees 8 elements in both `op` and `vp`.
        unsafe {
            let a = _mm256_loadu_ps(op);
            let v = _mm256_loadu_ps(vp);
            _mm256_storeu_ps(op, _mm256_mul_ps(a, v));
            op = op.add(8);
            vp = vp.add(8);
        }
        rem -= 8;
    }

    if rem >= 4 {
        // SAFETY: `rem >= 4` guarantees 4 elements in both `op` and `vp`.
        unsafe {
            let a = _mm_loadu_ps(op);
            let v = _mm_loadu_ps(vp);
            _mm_storeu_ps(op, _mm_mul_ps(a, v));
            op = op.add(4);
            vp = vp.add(4);
        }
        rem -= 4;
    }

    while rem > 0 {
        // SAFETY: `rem > 0` guarantees valid elements at `op` and `vp`.
        unsafe {
            *op *= *vp;
            op = op.add(1);
            vp = vp.add(1);
        }
        rem -= 1;
    }
}

pub(crate) fn mul_data(out: &mut [f32], vol: &[f32]) {
    if std::arch::is_x86_feature_detected!("avx2") {
        // SAFETY: AVX2 availability verified at runtime above.
        unsafe { mul_data_avx2(out, vol) };
    } else {
        crate::volume_mul::mul_data_scalar(out, vol);
    }
}

/// Scales both stereo planes under a single hoisted AVX2 feature check.
#[target_feature(enable = "avx2")]
unsafe fn scale_stereo_avx2(left: &mut [f32], left_gain: f32, right: &mut [f32], right_gain: f32) {
    // SAFETY: `avx2` is enabled on this function.
    unsafe {
        mul_block_avx2_inner(left, left_gain);
        mul_block_avx2_inner(right, right_gain);
    }
}

pub(crate) fn scale_stereo(left: &mut [f32], left_gain: f32, right: &mut [f32], right_gain: f32) {
    if std::arch::is_x86_feature_detected!("avx2") {
        // SAFETY: AVX2 availability verified at runtime above.
        unsafe { scale_stereo_avx2(left, left_gain, right, right_gain) };
    } else {
        crate::volume_mul::mul_block_scalar(left, left_gain);
        crate::volume_mul::mul_block_scalar(right, right_gain);
    }
}

/// 8-wide AVX2 (4x unrolled = 32 floats/iter) elementwise add `first[i] += other[i]`.
#[target_feature(enable = "avx2")]
unsafe fn add_plane_avx2(first: &mut [f32], other: &[f32]) {
    let mut rem = first.len().min(other.len());
    let mut fp = first.as_mut_ptr();
    let mut op = other.as_ptr();

    if rem >= 32 {
        let mut peel = align32_peel(fp);
        if peel >= 4 {
            // SAFETY: `4 <= peel <= 7 < 32 <= rem` guarantees 4 elements in both streams.
            unsafe {
                let a = _mm_loadu_ps(fp);
                let b = _mm_loadu_ps(op);
                _mm_storeu_ps(fp, _mm_add_ps(a, b));
                fp = fp.add(4);
                op = op.add(4);
            }
            peel -= 4;
            rem -= 4;
        }
        while peel > 0 {
            // SAFETY: `peel <= 3 < rem` guarantees valid elements at `fp` and `op`.
            unsafe {
                *fp += *op;
                fp = fp.add(1);
                op = op.add(1);
            }
            peel -= 1;
            rem -= 1;
        }
        // `fp` is now 32-byte aligned (`(fp as usize) & 31 == 0`).
        while rem >= 32 {
            // SAFETY: `fp` is 32-byte aligned and `rem >= 32` guarantees 32 elements in both streams.
            unsafe {
                let a0 = _mm256_load_ps(fp);
                let a1 = _mm256_load_ps(fp.add(8));
                let a2 = _mm256_load_ps(fp.add(16));
                let a3 = _mm256_load_ps(fp.add(24));
                let b0 = _mm256_loadu_ps(op);
                let b1 = _mm256_loadu_ps(op.add(8));
                let b2 = _mm256_loadu_ps(op.add(16));
                let b3 = _mm256_loadu_ps(op.add(24));
                _mm256_store_ps(fp, _mm256_add_ps(a0, b0));
                _mm256_store_ps(fp.add(8), _mm256_add_ps(a1, b1));
                _mm256_store_ps(fp.add(16), _mm256_add_ps(a2, b2));
                _mm256_store_ps(fp.add(24), _mm256_add_ps(a3, b3));
                fp = fp.add(32);
                op = op.add(32);
            }
            rem -= 32;
        }
    }

    while rem >= 8 {
        // SAFETY: `rem >= 8` guarantees 8 elements in both `fp` and `op`.
        unsafe {
            let a = _mm256_loadu_ps(fp);
            let b = _mm256_loadu_ps(op);
            _mm256_storeu_ps(fp, _mm256_add_ps(a, b));
            fp = fp.add(8);
            op = op.add(8);
        }
        rem -= 8;
    }

    if rem >= 4 {
        // SAFETY: `rem >= 4` guarantees 4 elements in both `fp` and `op`.
        unsafe {
            let a = _mm_loadu_ps(fp);
            let b = _mm_loadu_ps(op);
            _mm_storeu_ps(fp, _mm_add_ps(a, b));
            fp = fp.add(4);
            op = op.add(4);
        }
        rem -= 4;
    }

    while rem > 0 {
        // SAFETY: `rem > 0` guarantees valid elements at `fp` and `op`.
        unsafe {
            *fp += *op;
            fp = fp.add(1);
            op = op.add(1);
        }
        rem -= 1;
    }
}

pub(crate) fn add_plane(first: &mut [f32], other: &[f32]) {
    if std::arch::is_x86_feature_detected!("avx2") {
        // SAFETY: AVX2 availability verified at runtime above.
        unsafe { add_plane_avx2(first, other) };
    } else {
        crate::audio_input::add_plane_scalar(first, other);
    }
}

/// Single-pass fused 8-wide AVX2 downmix across equal-length planes.
///
/// Sums planes in exact order `(((first + others[0]) + others[1]) + ...) * scale`
/// per vector, avoiding repeated reads/writes of `first` across passes while
/// keeping every IEEE-754 rounding step bit-identical to the 3-pass scalar form.
#[target_feature(enable = "avx2")]
unsafe fn downmix_equal_planes_avx2(first: &mut [f32], others: &mut [&mut [f32]], scale: f32) {
    let n = others.iter().fold(first.len(), |acc, p| acc.min(p.len()));
    let vscale = _mm256_set1_ps(scale);
    let fp = first.as_mut_ptr();
    let mut off = 0usize;

    if n >= 32 {
        let peel = align32_peel(fp);
        while off < peel {
            // SAFETY: `off < peel <= 7 < 32 <= n` guarantees valid elements in every plane.
            unsafe {
                let mut sum = *fp.add(off);
                for other in others.iter() {
                    sum += *other.as_ptr().add(off);
                }
                let mean = sum * scale;
                *fp.add(off) = mean;
                for other in others.iter_mut() {
                    *other.as_mut_ptr().add(off) = mean;
                }
            }
            off += 1;
        }
        while off + 32 <= n {
            // SAFETY: `fp.add(off)` is 32-byte aligned and `off + 32 <= n` guarantees 32 elements in every plane.
            unsafe {
                let mut a0 = _mm256_load_ps(fp.add(off));
                let mut a1 = _mm256_load_ps(fp.add(off + 8));
                let mut a2 = _mm256_load_ps(fp.add(off + 16));
                let mut a3 = _mm256_load_ps(fp.add(off + 24));
                for other in others.iter() {
                    let op = other.as_ptr().add(off);
                    a0 = _mm256_add_ps(a0, _mm256_loadu_ps(op));
                    a1 = _mm256_add_ps(a1, _mm256_loadu_ps(op.add(8)));
                    a2 = _mm256_add_ps(a2, _mm256_loadu_ps(op.add(16)));
                    a3 = _mm256_add_ps(a3, _mm256_loadu_ps(op.add(24)));
                }
                a0 = _mm256_mul_ps(a0, vscale);
                a1 = _mm256_mul_ps(a1, vscale);
                a2 = _mm256_mul_ps(a2, vscale);
                a3 = _mm256_mul_ps(a3, vscale);
                _mm256_store_ps(fp.add(off), a0);
                _mm256_store_ps(fp.add(off + 8), a1);
                _mm256_store_ps(fp.add(off + 16), a2);
                _mm256_store_ps(fp.add(off + 24), a3);
                for other in others.iter_mut() {
                    let op = other.as_mut_ptr().add(off);
                    _mm256_storeu_ps(op, a0);
                    _mm256_storeu_ps(op.add(8), a1);
                    _mm256_storeu_ps(op.add(16), a2);
                    _mm256_storeu_ps(op.add(24), a3);
                }
            }
            off += 32;
        }
    }

    while off + 8 <= n {
        // SAFETY: `off + 8 <= n` guarantees 8 elements in `first` and every slice in `others`.
        unsafe {
            let mut a = _mm256_loadu_ps(fp.add(off));
            for other in others.iter() {
                a = _mm256_add_ps(a, _mm256_loadu_ps(other.as_ptr().add(off)));
            }
            a = _mm256_mul_ps(a, vscale);
            _mm256_storeu_ps(fp.add(off), a);
            for other in others.iter_mut() {
                _mm256_storeu_ps(other.as_mut_ptr().add(off), a);
            }
        }
        off += 8;
    }

    if off + 4 <= n {
        let vscale128 = _mm256_castps256_ps128(vscale);
        // SAFETY: `off + 4 <= n` guarantees 4 elements in `first` and every slice in `others`.
        unsafe {
            let mut a = _mm_loadu_ps(fp.add(off));
            for other in others.iter() {
                a = _mm_add_ps(a, _mm_loadu_ps(other.as_ptr().add(off)));
            }
            a = _mm_mul_ps(a, vscale128);
            _mm_storeu_ps(fp.add(off), a);
            for other in others.iter_mut() {
                _mm_storeu_ps(other.as_mut_ptr().add(off), a);
            }
        }
        off += 4;
    }

    while off < n {
        // SAFETY: `off < n` guarantees valid elements in `first` and every slice in `others`.
        unsafe {
            let mut sum = *fp.add(off);
            for other in others.iter() {
                sum += *other.as_ptr().add(off);
            }
            let mean = sum * scale;
            *fp.add(off) = mean;
            for other in others.iter_mut() {
                *other.as_mut_ptr().add(off) = mean;
            }
        }
        off += 1;
    }
}

pub(crate) fn downmix_equal_planes(first: &mut [f32], others: &mut [&mut [f32]], scale: f32) {
    if std::arch::is_x86_feature_detected!("avx2") {
        // SAFETY: AVX2 availability verified at runtime above.
        unsafe { downmix_equal_planes_avx2(first, others, scale) };
    } else {
        for other in others.iter() {
            crate::audio_input::add_plane_scalar(first, other);
        }
        crate::volume_mul::mul_block_scalar(first, scale);
        for other in others.iter_mut() {
            crate::audio_input::copy_plane(first, other);
        }
    }
}

/// Non-FMA AVX2 `out[i] += input[i] * gains[i]` (#6569): separate
/// `_mm256_mul_ps` and `_mm256_add_ps` (never FMA) so rounding matches
/// IEEE-754 scalar `o + inp * g` bit for bit.
///
/// # Safety
///
/// Caller must ensure the running CPU supports `avx2`.
#[target_feature(enable = "avx2")]
unsafe fn mix_add_slice_avx2(out: &mut [f32], input: &[f32], gains: &[f32]) {
    let len = out.len().min(input.len()).min(gains.len());
    let mut i = 0usize;
    let out_ptr = out.as_mut_ptr();
    let in_ptr = input.as_ptr();
    let g_ptr = gains.as_ptr();

    while i + 16 <= len {
        // SAFETY: `i + 16 <= len <= out.len(), input.len(), gains.len()`.
        unsafe {
            let o0 = _mm256_loadu_ps(out_ptr.add(i));
            let a0 = _mm256_loadu_ps(in_ptr.add(i));
            let g0 = _mm256_loadu_ps(g_ptr.add(i));
            let o1 = _mm256_loadu_ps(out_ptr.add(i + 8));
            let a1 = _mm256_loadu_ps(in_ptr.add(i + 8));
            let g1 = _mm256_loadu_ps(g_ptr.add(i + 8));
            let r0 = _mm256_add_ps(o0, _mm256_mul_ps(a0, g0));
            let r1 = _mm256_add_ps(o1, _mm256_mul_ps(a1, g1));
            _mm256_storeu_ps(out_ptr.add(i), r0);
            _mm256_storeu_ps(out_ptr.add(i + 8), r1);
        }
        i += 16;
    }
    while i + 8 <= len {
        // SAFETY: `i + 8 <= len <= out.len(), input.len(), gains.len()`.
        unsafe {
            let o0 = _mm256_loadu_ps(out_ptr.add(i));
            let a0 = _mm256_loadu_ps(in_ptr.add(i));
            let g0 = _mm256_loadu_ps(g_ptr.add(i));
            let r0 = _mm256_add_ps(o0, _mm256_mul_ps(a0, g0));
            _mm256_storeu_ps(out_ptr.add(i), r0);
        }
        i += 8;
    }
    if i < len {
        crate::transition_audio::mix_add_slice_scalar(
            &mut out[i..len],
            &input[i..len],
            &gains[i..len],
        );
    }
}

pub(crate) fn mix_add_slice(out: &mut [f32], input: &[f32], gains: &[f32]) {
    if std::arch::is_x86_feature_detected!("avx2") {
        // SAFETY: the CPU has AVX2, checked on the line above.
        unsafe {
            mix_add_slice_avx2(out, input, gains);
        }
    } else {
        crate::transition_audio::mix_add_slice_scalar(out, input, gains);
    }
}
