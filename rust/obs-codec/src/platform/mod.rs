//! Platform boundary for the Annex B start-code scanner.
//! The portable search and short-word prologue remain in `nal.rs`.

cfg_select! {
    target_arch = "x86_64" => {
        use core::arch::x86_64::{
            _mm256_cmpeq_epi8, _mm256_loadu_si256, _mm256_movemask_epi8, _mm256_set1_epi8,
            _mm256_setzero_si256,
        };

        use crate::nal::BLOCK;

        /// Return the first exact start code in the full blocks starting at `i`,
        /// or the first unscanned position as `Err`. A CPU without AVX2 leaves
        /// `i` unchanged, letting the caller use the portable block scan.
        pub(crate) fn scan_blocks(data: &[u8], i: usize) -> Result<usize, usize> {
            if !std::arch::is_x86_feature_detected!("avx2") {
                return Err(i);
            }
            // SAFETY: AVX2 is detected; all loads are bounded by scan_avx2.
            #[allow(unsafe_code)]
            unsafe {
                scan_avx2(data, i)
            }
        }

        /// # Safety
        /// AVX2 is supported.
        #[allow(unsafe_code)] // feature-checked unaligned vector loads
        #[target_feature(enable = "avx2")]
        unsafe fn scan_avx2(data: &[u8], mut i: usize) -> Result<usize, usize> {
            let searchable = data.len().saturating_sub(3);
            if i > searchable {
                return Err(i);
            }
            let zero = _mm256_setzero_si256();
            let one = _mm256_set1_epi8(1);
            while i + BLOCK <= searchable {
                // SAFETY: a full 64-byte block is inside the slice, with three
                // extra bytes following it as required by the C's final-position
                // rule. Both vector loads allow unaligned input.
                let (lo, hi) = unsafe {
                    (
                        _mm256_loadu_si256(data.as_ptr().add(i).cast()),
                        _mm256_loadu_si256(data.as_ptr().add(i + 32).cast()),
                    )
                };
                let zeros = u64::from(_mm256_movemask_epi8(_mm256_cmpeq_epi8(lo, zero)) as u32)
                    | (u64::from(_mm256_movemask_epi8(_mm256_cmpeq_epi8(hi, zero)) as u32) << 32);
                let pairs = zeros & (zeros >> 1);
                // A zero pair may cross the end of the block starting in its last
                // byte. Otherwise no adjacent zeros anywhere means no start code.
                if pairs | (zeros >> 63) != 0 {
                    if pairs != 0 {
                        let ones =
                            u64::from(_mm256_movemask_epi8(_mm256_cmpeq_epi8(lo, one)) as u32)
                                | (u64::from(
                                    _mm256_movemask_epi8(_mm256_cmpeq_epi8(hi, one)) as u32
                                ) << 32);
                        let hits = pairs & (ones >> 2);
                        if hits != 0 {
                            return Ok(i + hits.trailing_zeros() as usize);
                        }
                    }
                    // The last two positions need bytes from the next block; check
                    // in order, after every interior position has been rejected.
                    if pairs >> 62 != 0 && data[i + 64] == 1 {
                        return Ok(i + 62);
                    }
                    if zeros >> 63 != 0 && data[i + 64] == 0 && data[i + 65] == 1 {
                        return Ok(i + 63);
                    }
                }
                i += BLOCK;
            }
            Err(i)
        }
    }
    _ => {
        /// No native bulk scanner on this host; leave the position unchanged.
        #[inline]
        pub(crate) fn scan_blocks(_data: &[u8], i: usize) -> Result<usize, usize> {
            Err(i)
        }
    }
}
