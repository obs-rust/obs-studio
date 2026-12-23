//! The platform boundary (obs-rust/obs-studio#323): the only place in the
//! safe core that selects on the host. Here it picks the SIMD copies of the
//! sample-peak and true-peak loops at run time (#3415, #6571).

cfg_select! {
    target_arch = "x86_64" => {
        /// The existing AVX2-compiled loop for short and exceptional packets.
        #[inline(never)]
        #[target_feature(enable = "avx2")]
        fn true_peak_avx2_fallback(prev: [f32; 4], samples: &[f32], frames: usize) -> f32 {
            crate::peak::true_peak_scalar(prev, samples, frames)
        }

        /// Absolute IEEE encodings can be compared as unsigned integers.
        /// This cheap scan screens exceptional inputs before oversampling;
        /// an exceptional packet never pays for two interpolation passes.
        #[allow(unsafe_code)]
        #[target_feature(enable = "avx2")]
        fn true_peak_sample_max(prev: [f32; 4], samples: &[f32]) -> Option<u32> {
            use std::arch::x86_64::{
                _mm_and_si128, _mm_loadu_si128, _mm_max_epu32, _mm_storeu_si128, _mm256_and_si256,
                _mm256_castsi256_ps, _mm256_castsi256_si128, _mm256_cmpgt_epi32,
                _mm256_extracti128_si256, _mm256_loadu_si256, _mm256_max_epu32, _mm256_movemask_ps,
                _mm256_set1_epi32, _mm256_zextsi128_si256,
            };
            let (blocks, tail) = samples.as_chunks::<16>();
            let mask = _mm256_set1_epi32(i32::MAX);
            // SAFETY: prev contains exactly four floats.
            let history = unsafe { _mm_loadu_si128(prev.as_ptr().cast()) };
            let mut both = _mm256_and_si256(_mm256_zextsi128_si256(history), mask);
            let bound = _mm256_set1_epi32(0x7d00_0000);
            let exceptional =
                |v| _mm256_movemask_ps(_mm256_castsi256_ps(_mm256_cmpgt_epi32(v, bound))) != 0;
            if exceptional(both) {
                return None;
            }
            for block in blocks {
                // SAFETY: both unaligned vectors are within the 16-float block.
                let lo = unsafe { _mm256_loadu_si256(block.as_ptr().cast()) };
                let hi = unsafe { _mm256_loadu_si256(block.as_ptr().add(8).cast()) };
                let block_max =
                    _mm256_max_epu32(_mm256_and_si256(lo, mask), _mm256_and_si256(hi, mask));
                // Exit at the first exceptional block; no oversampling has
                // happened and the original ordered kernel can take over.
                if exceptional(block_max) {
                    return None;
                }
                both = _mm256_max_epu32(both, block_max);
            }
            let mut lanes = _mm_max_epu32(
                _mm256_castsi256_si128(both),
                _mm256_extracti128_si256::<1>(both),
            );
            for group in tail.as_chunks::<4>().0 {
                // SAFETY: one complete group of four floats.
                let v = unsafe { _mm_loadu_si128(group.as_ptr().cast()) };
                lanes = _mm_max_epu32(lanes, _mm_and_si128(v, _mm256_castsi256_si128(mask)));
            }
            let mut bits = [0u32; 4];
            // SAFETY: four destination lanes.
            unsafe { _mm_storeu_si128(bits.as_mut_ptr().cast(), lanes) };
            let max = bits[0].max(bits[1]).max(bits[2]).max(bits[3]);
            // Every interpolation coefficient has absolute value below 1:
            // four terms with magnitudes at most 2^123 cannot overflow.
            // Reject NaNs, infinities and extreme values, plus subnormal-only
            // packets whose scalar comparisons can depend on FP denormal mode.
            (max == 0 || (0x0080_0000..=0x7d00_0000).contains(&max)).then_some(max)
        }

        /// Evaluate two consecutive four-tap interpolation windows together.
        /// Each 128-bit half carries one window's four output phases.
        #[allow(unsafe_code)]
        #[target_feature(enable = "avx2")]
        fn true_peak_avx2(prev: [f32; 4], samples: &[f32], frames: usize) -> f32 {
            use crate::peak::{M1, M3, P1, P3};
            use std::arch::x86_64::{
                _mm_loadu_ps, _mm_max_epu32, _mm_storeu_si128, _mm256_add_ps, _mm256_and_si256,
                _mm256_castps_si256, _mm256_castsi256_si128, _mm256_extracti128_si256,
                _mm256_max_epu32, _mm256_mul_ps, _mm256_permutevar8x32_ps, _mm256_set_m128,
                _mm256_set1_epi32, _mm256_setr_epi32, _mm256_setr_ps, _mm256_setzero_si256,
            };
            let span = &samples[..frames / 4 * 4];
            let Some(sample_peak) = true_peak_sample_max(prev, span) else {
                return true_peak_avx2_fallback(prev, samples, frames);
            };
            let (groups, _) = span.as_chunks::<4>();
            let coefficients = |tap: usize| {
                _mm256_setr_ps(
                    M3[tap], M1[tap], P1[tap], P3[tap], M3[tap], M1[tap], P1[tap], P3[tap],
                )
            };
            let (k0, k1, k2, k3) = (
                coefficients(0),
                coefficients(1),
                coefficients(2),
                coefficients(3),
            );
            let abs_mask256 = _mm256_set1_epi32(i32::MAX);
            // SAFETY: prev has four floats and each group is exactly four.
            unsafe {
                let mut work = _mm_loadu_ps(prev.as_ptr());
                let mut peak0 = _mm256_setzero_si256();
                let mut peak1 = _mm256_setzero_si256();
                for group in groups {
                    let new = _mm_loadu_ps(group.as_ptr());
                    let win = _mm256_set_m128(new, work);
                    // Broadcast each adjacent pair of tap values into a
                    // 256-bit vector, four output phases in each half.
                    let splat = |lo, hi| {
                        _mm256_permutevar8x32_ps(
                            win,
                            _mm256_setr_epi32(lo, lo, lo, lo, hi, hi, hi, hi),
                        )
                    };
                    let t1 = splat(1, 2);
                    let t2 = splat(2, 3);
                    let t3 = splat(3, 4);
                    let t4 = splat(4, 5);
                    let t5 = splat(5, 6);
                    let t6 = splat(6, 7);
                    let cross = |t0, t1, t2, t3| {
                        // Keep four mul and three add operations in that order.
                        let a = _mm256_mul_ps(t0, k0);
                        let b = _mm256_mul_ps(t1, k1);
                        let c = _mm256_mul_ps(t2, k2);
                        let d = _mm256_mul_ps(t3, k3);
                        _mm256_and_si256(
                            _mm256_castps_si256(_mm256_add_ps(
                                _mm256_add_ps(_mm256_add_ps(a, b), c),
                                d,
                            )),
                            abs_mask256,
                        )
                    };
                    peak0 = _mm256_max_epu32(peak0, cross(t1, t2, t3, t4));
                    peak1 = _mm256_max_epu32(peak1, cross(t3, t4, t5, t6));
                    work = new;
                }
                // The range check established that all these absolute
                // values are finite and the maximum is zero or normal.
                let peaks = _mm256_max_epu32(peak0, peak1);
                let peak = _mm_max_epu32(
                    _mm256_castsi256_si128(peaks),
                    _mm256_extracti128_si256::<1>(peaks),
                );
                let mut lanes = [0u32; 4];
                _mm_storeu_si128(lanes.as_mut_ptr().cast(), peak);
                f32::from_bits(
                    sample_peak
                        .max(lanes[0])
                        .max(lanes[1])
                        .max(lanes[2])
                        .max(lanes[3]),
                )
            }
        }

        /// Runs the AVX2 copy when the CPU has it, else the scalar loop.
        pub(crate) fn true_peak(prev: [f32; 4], samples: &[f32], frames: usize) -> f32 {
            if std::arch::is_x86_feature_detected!("avx2") {
                // SAFETY: the CPU was just checked for AVX2.
                #[allow(unsafe_code)]
                unsafe {
                    if frames < 256 {
                        true_peak_avx2_fallback(prev, samples, frames)
                    } else {
                        true_peak_avx2(prev, samples, frames)
                    }
                }
            } else {
                crate::peak::true_peak_scalar(prev, samples, frames)
            }
        }

        /// Sign-cleared IEEE-754 encodings sort by magnitude, with every NaN above
        /// infinity. Reduce once in integer lanes, then replay the ordered
        /// comparisons for NaNs and subnormal maxima.
        #[allow(unsafe_code)]
        #[target_feature(enable = "avx2")]
        fn sample_peak_avx2(prev: [f32; 4], samples: &[f32], frames: usize) -> f32 {
            use std::arch::x86_64::{
                _mm_and_si128, _mm_loadu_si128, _mm_max_epu32, _mm_storeu_si128, _mm256_and_si256,
                _mm256_castsi256_si128, _mm256_extracti128_si256, _mm256_loadu_si256,
                _mm256_max_epu32, _mm256_set1_epi32, _mm256_setzero_si256, _mm256_zextsi128_si256,
            };
            let (blocks, tail) = samples[..frames / 4 * 4].as_chunks::<16>();
            let mask = _mm256_set1_epi32(i32::MAX);
            // SAFETY: prev contains exactly four floats.
            let history = unsafe { _mm_loadu_si128(prev.as_ptr().cast()) };
            let mut a = _mm256_and_si256(_mm256_zextsi128_si256(history), mask);
            let mut b = _mm256_setzero_si256();
            for block in blocks {
                // SAFETY: each block holds two complete unaligned eight-float vectors.
                let lo = unsafe { _mm256_loadu_si256(block.as_ptr().cast()) };
                // SAFETY: the second vector spans elements 8..16 of this block.
                let hi = unsafe { _mm256_loadu_si256(block.as_ptr().add(8).cast()) };
                a = _mm256_max_epu32(a, _mm256_and_si256(lo, mask));
                b = _mm256_max_epu32(b, _mm256_and_si256(hi, mask));
            }
            let both = _mm256_max_epu32(a, b);
            let mut lanes = _mm_max_epu32(
                _mm256_castsi256_si128(both),
                _mm256_extracti128_si256::<1>(both),
            );
            for group in tail.as_chunks::<4>().0 {
                // SAFETY: the array contains exactly four floats.
                let v = unsafe { _mm_loadu_si128(group.as_ptr().cast()) };
                lanes = _mm_max_epu32(lanes, _mm_and_si128(v, _mm256_castsi256_si128(mask)));
            }
            let mut bits = [0u32; 4];
            // SAFETY: bits has room for all four lanes.
            unsafe { _mm_storeu_si128(bits.as_mut_ptr().cast(), lanes) };
            let peak = f32::from_bits(bits[0].max(bits[1]).max(bits[2]).max(bits[3]));
            // A subnormal maximum must also respect the active FP denormal mode.
            if peak.is_nan() || peak.is_subnormal() {
                return crate::peak::sample_peak_scalar(prev, samples, frames);
            }
            peak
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
