//! Host conventions of the C that the safe cores follow.

/// Whether `util_mul_div64` (`util/util_uint64.h`) is exact 128-bit math
/// (`_umul128`, `_udiv128`), as on MSVC x64, instead of the wrapping
/// `uint64_t` formula every other host compiles.
pub(crate) const MUL_DIV64_IS_UDIV128: bool =
    cfg!(all(target_env = "msvc", target_arch = "x86_64"));

/// Whether an enum whose values are all non-negative (`enum
/// obs_transition_mode`, `enum obs_transition_scale_type`) is `unsigned int`,
/// as GCC and Clang make it (MinGW included), so `(int64_t)` of a stored
/// value with its top bit set (a mode loaded as -1) zero-extends. MSVC and clang-cl make every enum
/// `int`, which sign-extends.
pub(crate) const ENUMS_ARE_UNSIGNED: bool = !cfg!(target_env = "msvc");

/// Whether the two-stream audio kernels (`volume_mul::mul_data`) walk
/// 4-sample groups instead of a plain zip loop. Each is the form LLVM turns
/// into the faster loop on that target: on x86_64 the zip loop was 17 %
/// slower than GCC's and MSVC's vectorized C, the grouped one 3 %; on
/// aarch64 the grouped loop is one vector per iteration and 49 % slower
/// than clang's C, the zip loop level with it.
pub(crate) const GROUPED_AUDIO_LOOPS: bool = cfg!(target_arch = "x86_64");

// Runtime AVX2 for the volume multiply kernels (#3218, #3413, #6576): the
// same scalar loops, compiled again with AVX2 so LLVM widens them. Nothing is
// fused, so both paths give the same bits.
cfg_select! {
    target_arch = "x86_64" => {
        #[target_feature(enable = "avx2")]
        fn mul_block_avx2(out: &mut [f32], vol: f32) {
            crate::volume_mul::mul_block_scalar(out, vol);
        }

        pub(crate) fn mul_block(out: &mut [f32], vol: f32) {
            if std::arch::is_x86_feature_detected!("avx2") {
                // SAFETY: the CPU has AVX2, checked on the line above.
                #[allow(unsafe_code)]
                unsafe {
                    mul_block_avx2(out, vol);
                }
            } else {
                crate::volume_mul::mul_block_scalar(out, vol);
            }
        }

        #[target_feature(enable = "avx2")]
        fn mul_data_avx2(out: &mut [f32], vol: &[f32]) {
            crate::volume_mul::mul_data_scalar(out, vol);
        }

        pub(crate) fn mul_data(out: &mut [f32], vol: &[f32]) {
            if std::arch::is_x86_feature_detected!("avx2") {
                // SAFETY: the CPU has AVX2, checked on the line above.
                #[allow(unsafe_code)]
                unsafe {
                    mul_data_avx2(out, vol);
                }
            } else {
                crate::volume_mul::mul_data_scalar(out, vol);
            }
        }

        /// Non-FMA AVX2 `out[i] += input[i] * gains[i]` (#6569): separate
        /// `_mm256_mul_ps` and `_mm256_add_ps` (never FMA) so rounding matches
        /// IEEE-754 scalar `o + inp * g` bit for bit.
        #[allow(unsafe_code)]
        #[target_feature(enable = "avx2")]
        fn mix_add_slice_avx2(out: &mut [f32], input: &[f32], gains: &[f32]) {
            use std::arch::x86_64::{
                _mm256_add_ps, _mm256_loadu_ps, _mm256_mul_ps, _mm256_storeu_ps,
            };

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
                #[allow(unsafe_code)]
                unsafe {
                    mix_add_slice_avx2(out, input, gains);
                }
            } else {
                crate::transition_audio::mix_add_slice_scalar(out, input, gains);
            }
        }
    }
    target_arch = "aarch64" => {
        pub(crate) fn mul_block(out: &mut [f32], vol: f32) {
            crate::volume_mul::mul_block_scalar(out, vol);
        }

        pub(crate) fn mul_data(out: &mut [f32], vol: &[f32]) {
            crate::volume_mul::mul_data_scalar(out, vol);
        }

        /// Non-FMA AArch64 NEON `out[i] += input[i] * gains[i]` (#6569):
        /// separate `vmulq_f32` and `vaddq_f32` (never FMA) so rounding matches
        /// IEEE-754 scalar `o + inp * g` bit for bit.
        #[allow(unsafe_code)]
        pub(crate) fn mix_add_slice(out: &mut [f32], input: &[f32], gains: &[f32]) {
            use std::arch::aarch64::{vaddq_f32, vld1q_f32, vmulq_f32, vst1q_f32};

            let len = out.len().min(input.len()).min(gains.len());
            let mut i = 0usize;
            let out_ptr = out.as_mut_ptr();
            let in_ptr = input.as_ptr();
            let g_ptr = gains.as_ptr();

            while i + 8 <= len {
                // SAFETY: NEON is mandatory on AArch64; `i + 8 <= len` stays
                // within all three slices.
                unsafe {
                    let o0 = vld1q_f32(out_ptr.add(i));
                    let a0 = vld1q_f32(in_ptr.add(i));
                    let g0 = vld1q_f32(g_ptr.add(i));
                    let o1 = vld1q_f32(out_ptr.add(i + 4));
                    let a1 = vld1q_f32(in_ptr.add(i + 4));
                    let g1 = vld1q_f32(g_ptr.add(i + 4));
                    let r0 = vaddq_f32(o0, vmulq_f32(a0, g0));
                    let r1 = vaddq_f32(o1, vmulq_f32(a1, g1));
                    vst1q_f32(out_ptr.add(i), r0);
                    vst1q_f32(out_ptr.add(i + 4), r1);
                }
                i += 8;
            }
            while i + 4 <= len {
                // SAFETY: `i + 4 <= len` stays within all three slices.
                unsafe {
                    let o0 = vld1q_f32(out_ptr.add(i));
                    let a0 = vld1q_f32(in_ptr.add(i));
                    let g0 = vld1q_f32(g_ptr.add(i));
                    let r0 = vaddq_f32(o0, vmulq_f32(a0, g0));
                    vst1q_f32(out_ptr.add(i), r0);
                }
                i += 4;
            }
            if i < len {
                crate::transition_audio::mix_add_slice_scalar(
                    &mut out[i..len],
                    &input[i..len],
                    &gains[i..len],
                );
            }
        }
    }
    _ => {
        pub(crate) fn mul_block(out: &mut [f32], vol: f32) {
            crate::volume_mul::mul_block_scalar(out, vol);
        }

        pub(crate) fn mul_data(out: &mut [f32], vol: &[f32]) {
            crate::volume_mul::mul_data_scalar(out, vol);
        }

        pub(crate) fn mix_add_slice(out: &mut [f32], input: &[f32], gains: &[f32]) {
            crate::transition_audio::mix_add_slice_scalar(out, input, gains);
        }
    }
}
