//! The platform boundary (obs-rust/obs-studio#323): the only place in the
//! safe core that selects on the host. Here it picks the SIMD copies of the
//! sample-peak and true-peak loops at run time (#3415, #6571).

cfg_select! {
    target_arch = "x86_64" => {
        /// [`crate::peak::true_peak_scalar`] compiled for AVX2.
        #[target_feature(enable = "avx2")]
        fn true_peak_avx2(prev: [f32; 4], samples: &[f32], frames: usize) -> f32 {
            crate::peak::true_peak_scalar(prev, samples, frames)
        }

        /// Runs the AVX2 copy when the CPU has it, else the scalar loop.
        pub(crate) fn true_peak(prev: [f32; 4], samples: &[f32], frames: usize) -> f32 {
            if std::arch::is_x86_feature_detected!("avx2") {
                // SAFETY: the CPU was just checked for AVX2.
                #[allow(unsafe_code)]
                unsafe {
                    true_peak_avx2(prev, samples, frames)
                }
            } else {
                crate::peak::true_peak_scalar(prev, samples, frames)
            }
        }

        /// 16-lane unrolled AVX2 sample-peak reduction with bit-exact NaN
        /// detection: summing non-negative floats (`abs(v)`) is NaN if and
        /// only if at least one input lane was NaN; on that cold path we fall
        /// back to [`crate::peak::sample_peak_scalar`] to preserve exact
        /// lane-by-lane `_mm_max_ps` NaN overwrite order.
        #[allow(unsafe_code)]
        #[target_feature(enable = "avx2")]
        unsafe fn sample_peak_avx2(prev: [f32; 4], samples: &[f32], frames: usize) -> f32 {
            use std::arch::x86_64::{
                _CMP_UNORD_Q, _mm_andnot_ps, _mm_loadu_ps, _mm_max_ps, _mm_set1_ps, _mm_storeu_ps,
                _mm256_add_ps, _mm256_andnot_ps, _mm256_castps256_ps128, _mm256_cmp_ps,
                _mm256_extractf128_ps, _mm256_loadu_ps, _mm256_max_ps, _mm256_movemask_ps,
                _mm256_set1_ps,
            };

            let n = frames / 4 * 4;
            let slice = &samples[..n];
            let sign_256 = _mm256_set1_ps(-0.0);
            let sign_128 = _mm_set1_ps(-0.0);
            // SAFETY: `prev` has 4 contiguous `f32` elements.
            let prev_abs = _mm_andnot_ps(sign_128, unsafe { _mm_loadu_ps(prev.as_ptr()) });
            let mut prev_pad = [0.0f32; 8];
            // SAFETY: `prev_pad` has 8 elements; writing first 4.
            unsafe { _mm_storeu_ps(prev_pad.as_mut_ptr(), prev_abs) };
            // SAFETY: `prev_pad` has 8 elements.
            let mut acc0 = unsafe { _mm256_loadu_ps(prev_pad.as_ptr()) };
            let mut acc1 = _mm256_set1_ps(0.0);
            let mut nan_sum = acc0;

            let mut ptr = slice.as_ptr();
            let mut rem = n;
            while rem >= 16 {
                // SAFETY: `rem >= 16` guarantees 16 readable floats from `ptr`.
                let v0 = _mm256_andnot_ps(sign_256, unsafe { _mm256_loadu_ps(ptr) });
                // SAFETY: `rem >= 16` guarantees 8 readable floats from `ptr.add(8)`.
                let v1 = _mm256_andnot_ps(sign_256, unsafe { _mm256_loadu_ps(ptr.add(8)) });
                acc0 = _mm256_max_ps(acc0, v0);
                acc1 = _mm256_max_ps(acc1, v1);
                nan_sum = _mm256_add_ps(nan_sum, v0);
                nan_sum = _mm256_add_ps(nan_sum, v1);
                // SAFETY: advancing by 16 stays within `slice`.
                ptr = unsafe { ptr.add(16) };
                rem -= 16;
            }
            if rem >= 8 {
                // SAFETY: `rem >= 8` guarantees 8 readable floats from `ptr`.
                let v0 = _mm256_andnot_ps(sign_256, unsafe { _mm256_loadu_ps(ptr) });
                acc0 = _mm256_max_ps(acc0, v0);
                nan_sum = _mm256_add_ps(nan_sum, v0);
                // SAFETY: advancing by 8 stays within `slice`.
                ptr = unsafe { ptr.add(8) };
                rem -= 8;
            }
            if rem >= 4 {
                // SAFETY: `rem >= 4` guarantees 4 readable floats from `ptr`.
                let tail = _mm_andnot_ps(sign_128, unsafe { _mm_loadu_ps(ptr) });
                let mut tail_pad = [0.0f32; 8];
                // SAFETY: `tail_pad` has 8 elements; writing first 4.
                unsafe { _mm_storeu_ps(tail_pad.as_mut_ptr(), tail) };
                // SAFETY: `tail_pad` has 8 elements.
                let v_tail = unsafe { _mm256_loadu_ps(tail_pad.as_ptr()) };
                acc0 = _mm256_max_ps(acc0, v_tail);
                nan_sum = _mm256_add_ps(nan_sum, v_tail);
            }

            if _mm256_movemask_ps(_mm256_cmp_ps::<_CMP_UNORD_Q>(nan_sum, nan_sum)) != 0 {
                return crate::peak::sample_peak_scalar(prev, samples, frames);
            }

            let merged = _mm256_max_ps(acc0, acc1);
            let lo = _mm256_castps256_ps128(merged);
            let hi = _mm256_extractf128_ps::<1>(merged);
            let m4 = _mm_max_ps(lo, hi);
            let mut lanes = [0.0f32; 4];
            // SAFETY: `lanes` has 4 elements.
            unsafe { _mm_storeu_ps(lanes.as_mut_ptr(), m4) };
            lanes[0].max(lanes[1]).max(lanes[2]).max(lanes[3])
        }

        /// Runs the AVX2 copy when the CPU has it, else the scalar loop.
        pub(crate) fn sample_peak(prev: [f32; 4], samples: &[f32], frames: usize) -> f32 {
            if std::arch::is_x86_feature_detected!("avx2") {
                // SAFETY: the CPU was just checked for AVX2.
                #[allow(unsafe_code)]
                unsafe {
                    sample_peak_avx2(prev, samples, frames)
                }
            } else {
                crate::peak::sample_peak_scalar(prev, samples, frames)
            }
        }
    }
    target_arch = "aarch64" => {
        pub(crate) fn true_peak(prev: [f32; 4], samples: &[f32], frames: usize) -> f32 {
            crate::peak::true_peak_scalar(prev, samples, frames)
        }

        /// 8-lane unrolled AArch64 NEON sample-peak reduction with bit-exact
        /// NaN fallback to [`crate::peak::sample_peak_scalar`].
        #[allow(unsafe_code)]
        pub(crate) fn sample_peak(prev: [f32; 4], samples: &[f32], frames: usize) -> f32 {
            use std::arch::aarch64::{
                vabsq_f32, vaddq_f32, vceqq_f32, vdupq_n_f32, vld1q_f32, vmaxq_f32, vmaxvq_f32,
                vminvq_u32,
            };

            let n = frames / 4 * 4;
            let slice = &samples[..n];
            // SAFETY: NEON is mandatory on AArch64; `prev` has 4 elements and
            // pointer arithmetic stays strictly within `slice[..n]`.
            unsafe {
                let mut acc0 = vabsq_f32(vld1q_f32(prev.as_ptr()));
                let mut acc1 = vdupq_n_f32(0.0);
                let mut nan_sum = acc0;
                let mut ptr = slice.as_ptr();
                let mut rem = n;
                while rem >= 8 {
                    let v0 = vabsq_f32(vld1q_f32(ptr));
                    let v1 = vabsq_f32(vld1q_f32(ptr.add(4)));
                    acc0 = vmaxq_f32(acc0, v0);
                    acc1 = vmaxq_f32(acc1, v1);
                    nan_sum = vaddq_f32(nan_sum, v0);
                    nan_sum = vaddq_f32(nan_sum, v1);
                    ptr = ptr.add(8);
                    rem -= 8;
                }
                if rem >= 4 {
                    let v0 = vabsq_f32(vld1q_f32(ptr));
                    acc0 = vmaxq_f32(acc0, v0);
                    nan_sum = vaddq_f32(nan_sum, v0);
                }
                // `vceqq_f32(x, x)` is all-1s per lane iff `x` is not NaN.
                if vminvq_u32(vceqq_f32(nan_sum, nan_sum)) == 0 {
                    return crate::peak::sample_peak_scalar(prev, samples, frames);
                }
                vmaxvq_f32(vmaxq_f32(acc0, acc1))
            }
        }
    }
    _ => {
        pub(crate) fn true_peak(prev: [f32; 4], samples: &[f32], frames: usize) -> f32 {
            crate::peak::true_peak_scalar(prev, samples, frames)
        }

        pub(crate) fn sample_peak(prev: [f32; 4], samples: &[f32], frames: usize) -> f32 {
            crate::peak::sample_peak_scalar(prev, samples, frames)
        }
    }
}
