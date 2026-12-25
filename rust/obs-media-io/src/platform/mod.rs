//! The platform boundary (obs-rust/obs-studio#323): the only place in the
//! safe cores that selects on the host. Each OS child holds that host's
//! native code; the rest of the crate uses the neutral items exported here.
//! The `ban_platform_cfg_outside_boundary` Dylint rejects host `cfg`s and
//! native OS paths (`std::os::*`, `libc::`, Win32) outside this module and
//! [`crate::ffi`].

#[allow(unsafe_code)] // the cell is touched only while this thread holds the lock
mod re_mutex;
pub(crate) use re_mutex::ReMutex;

cfg_select! {
    target_os = "linux" => {
        #[allow(unsafe_code)] // pthread mutex calls; see the module docs
        mod unix;
        pub(crate) use unix::RecursiveMutex;
        #[allow(unsafe_code)] // scheduler, rlimit, sigaction; see the module docs
        mod linux;
        pub(crate) use linux::AudioThreadClass;
        pub(crate) use linux::{begin_graphics_thread_priority, end_graphics_thread_priority};

        /// Expands its items only on hosts that build the `audio-io.c` port.
        macro_rules! with_audio_thread_port {
            ($($item:item)*) => { $($item)* };
        }
    }
    target_os = "macos" => {
        #[allow(unsafe_code)] // pthread mutex calls; see the module docs
        mod unix;
        pub(crate) use unix::RecursiveMutex;
        #[allow(unsafe_code)] // Mach thread policy calls; see the module docs
        mod macos;
        pub(crate) use macos::AudioThreadClass;

        /// Expands its items only on hosts that build the `audio-io.c` port.
        macro_rules! with_audio_thread_port {
            ($($item:item)*) => { $($item)* };
        }
    }
    unix => {
        #[allow(unsafe_code)] // pthread mutex calls; see the module docs
        mod unix;
        pub(crate) use unix::AudioThreadClass;
        pub(crate) use unix::RecursiveMutex;
        pub(crate) use unix::{begin_graphics_thread_priority, end_graphics_thread_priority};

        /// Expands its items only on hosts that build the `audio-io.c` port.
        macro_rules! with_audio_thread_port {
            ($($item:item)*) => { $($item)* };
        }
    }
    windows => {
        #[allow(unsafe_code)] // Win32 critical section; see the module docs
        mod windows;
        pub(crate) use windows::AudioThreadClass;
        pub(crate) use windows::RecursiveMutex;

        /// Expands its items only on hosts that build the `audio-io.c` port.
        macro_rules! with_audio_thread_port {
            ($($item:item)*) => { $($item)* };
        }
    }
    _ => {
        /// This host keeps the C file, so the items are dropped.
        macro_rules! with_audio_thread_port {
            ($($item:item)*) => {};
        }
    }
}

pub(crate) use with_audio_thread_port;

cfg_select! {
    target_arch = "x86_64" => {
        /// [`crate::audio_clamp::clamp_samples_scalar`] compiled for AVX2.
        #[target_feature(enable = "avx2")]
        fn clamp_samples_avx2(buf: &mut [f32]) {
            crate::audio_clamp::clamp_samples_scalar(buf);
        }

        /// Runs the AVX2 copy when the CPU has it, else the scalar loop.
        pub(crate) fn clamp_samples(buf: &mut [f32]) {
            if std::arch::is_x86_feature_detected!("avx2") {
                // SAFETY: the CPU was just checked for AVX2.
                #[allow(unsafe_code)]
                unsafe {
                    clamp_samples_avx2(buf);
                }
            } else {
                crate::audio_clamp::clamp_samples_scalar(buf);
            }
        }
    }
    _ => {
        pub(crate) fn clamp_samples(buf: &mut [f32]) {
            crate::audio_clamp::clamp_samples_scalar(buf);
        }
    }
}

cfg_select! {
    target_arch = "x86_64" => {
        /// The AVX2 UYVX block kernels (#3206); the module allows unsafe AVX2.
        pub(crate) mod format_conversion_avx2;
        /// The SSE2 UYVX block kernels (#6151); the module allows unsafe SSE2.
        mod format_conversion_x86;

        #[cfg(test)]
        std::thread_local! {
            pub(crate) static FORMAT_DISPATCHES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
        }

        /// Eight pixels per AVX2 iteration. An odd block count uses the
        /// same kernel for its even prefix and SSE2 for the final block.
        /// The AVX2 store order differs from the C's per-block order when a
        /// linesize is under eight bytes, so short strides stay on SSE2.
        #[inline]
        fn avx2_available(blocks: usize, stride: usize) -> bool {
            #[cfg(test)]
            FORMAT_DISPATCHES.set(FORMAT_DISPATCHES.get() + 1);
            blocks >= 2 && stride >= 8 && std::arch::is_x86_feature_detected!("avx2")
        }

        /// Four pairs (eight pixels) per AVX2 iteration; a shorter row, and
        /// a host without AVX2, take the scalar row.
        #[inline]
        fn avx2_row_available(width_d2: usize) -> bool {
            #[cfg(test)]
            FORMAT_DISPATCHES.set(FORMAT_DISPATCHES.get() + 1);
            width_d2 >= 4 && std::arch::is_x86_feature_detected!("avx2")
        }
    }
    all(target_arch = "aarch64", target_endian = "little") => {
        /// The AArch64 NEON format conversion kernels (#6576); the module
        /// allows unsafe NEON intrinsics.
        pub(crate) mod format_conversion_neon;
        use crate::format_conversion as scalar;

        #[cfg(test)]
        std::thread_local! {
            pub(crate) static FORMAT_DISPATCHES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
        }

        /// Sixteen pixels (four blocks) per NEON `vld4q_u8` iteration; rows
        /// must not overlap within a chunk (`stride >= 16`). Shorter or
        /// overlapping rows stay on the scalar block loop.
        #[inline]
        fn neon_compress_available(blocks: usize, stride: usize) -> bool {
            #[cfg(test)]
            FORMAT_DISPATCHES.set(FORMAT_DISPATCHES.get() + 1);
            blocks >= 4 && stride >= 16
        }

        /// Eight pairs (16 pixels) for planar I420/NV12, or four words (8
        /// pixels) for packed 4:2:2; shorter rows stay on the scalar row.
        #[inline]
        fn neon_row_available(width_d2: usize, min_pairs: usize) -> bool {
            #[cfg(test)]
            FORMAT_DISPATCHES.set(FORMAT_DISPATCHES.get() + 1);
            width_d2 >= min_pairs
        }
    }
    _ => {
        use crate::format_conversion as scalar;
    }
}

// Bind dimensions to the selected kernel so a caller cannot reuse a SIMD
// selection with a different block count or stride. Only the slices change
// from row to row. Other hosts keep direct calls to the scalar code.
macro_rules! row_kernel {
    ($name:ident, $scalar:ident, $fallback:path, ($($dim:ident: $dt:ty),+),
     $x86_eligible:expr, $neon_eligible:expr, ($($row:ident: $ty:ty),+) $(, $odd_eligible:expr, $odd:path)?) => {
        #[inline]
        #[allow(unsafe_code)] // AVX2/NEON kernels require the eligibility check below
        pub(crate) fn $name($($dim: $dt),+) -> impl Fn($($ty),+) {
            cfg_select! {
                target_arch = "x86_64" => {{
                    let kernel: unsafe fn($($ty),+, $($dt),+) = if $x86_eligible {
                        let kernel = format_conversion_avx2::$name as unsafe fn($($ty),+, $($dt),+);
                        $(let kernel = if $odd_eligible { $odd } else { kernel };)?
                        kernel
                    } else {
                        $fallback
                    };
                    // SAFETY: only capable CPUs and eligible dimensions select
                    // AVX2. The conversion loop slices every plane to cover the
                    // same dimensions captured here.
                    move |$($row),+| unsafe { kernel($($row),+, $($dim),+) }
                }}
                all(target_arch = "aarch64", target_endian = "little") => {{
                    let kernel: unsafe fn($($ty),+, $($dt),+) = if $neon_eligible {
                        format_conversion_neon::$name
                    } else {
                        scalar::$scalar
                    };
                    // SAFETY: NEON is baseline on AArch64 and only eligible
                    // non-overlapping dimensions select the NEON kernel. The
                    // conversion loop slices every plane to cover the same
                    // dimensions captured here.
                    move |$($row),+| unsafe { kernel($($row),+, $($dim),+) }
                }}
                _ => {
                    move |$($row),+| scalar::$scalar($($row),+, $($dim),+)
                }
            }
        }
    };
}

row_kernel!(
    compress_uyvx_to_i420_rows, compress_uyvx_to_i420_scalar,
    format_conversion_x86::compress_uyvx_to_i420_rows,
    (blocks: usize, stride: usize), avx2_available(blocks, stride), neon_compress_available(blocks, stride),
    (line1: &[u8], line2: &[u8], luma: &mut [u8], u: &mut [u8], v: &mut [u8]), !blocks.is_multiple_of(2), format_conversion_avx2::compress_uyvx_to_i420_odd
);

row_kernel!(
    compress_uyvx_to_nv12_rows, compress_uyvx_to_nv12_scalar,
    format_conversion_x86::compress_uyvx_to_nv12_rows,
    (blocks: usize, stride: usize), avx2_available(blocks, stride), neon_compress_available(blocks, stride),
    (line1: &[u8], line2: &[u8], luma: &mut [u8], uv: &mut [u8]), !blocks.is_multiple_of(2), format_conversion_avx2::compress_uyvx_to_nv12_odd
);

row_kernel!(
    convert_uyvx_to_i444_rows, convert_uyvx_to_i444_scalar,
    format_conversion_x86::convert_uyvx_to_i444_rows,
    (blocks: usize, stride: usize), avx2_available(blocks, stride), neon_compress_available(blocks, stride),
    (line1: &[u8], line2: &[u8], luma: &mut [u8], u: &mut [u8], v: &mut [u8]), !blocks.is_multiple_of(2), format_conversion_avx2::convert_uyvx_to_i444_odd
);

row_kernel!(
    decompress_420_row, decompress_420_row_scalar,
    crate::format_conversion::decompress_420_row_scalar,
    (pairs: usize), avx2_row_available(pairs), neon_row_available(pairs, 8),
    (luma: &[u8], u: &[u8], v: &[u8], out: &mut [u8])
);

row_kernel!(
    decompress_nv12_row_pair, decompress_nv12_row_pair_scalar,
    crate::format_conversion::decompress_nv12_row_pair_scalar,
    (pairs: usize), avx2_row_available(pairs), neon_row_available(pairs, 8),
    (luma0: &[u8], luma1: &[u8], uv: &[u8], out0: &mut [u8], out1: &mut [u8])
);

row_kernel!(
    decompress_422_row, decompress_422_row_scalar,
    crate::format_conversion::decompress_422_row_scalar,
    (pairs: usize, leading_lum: bool), avx2_row_available(pairs), neon_row_available(pairs, 4),
    (input: &[u8], out: &mut [u8])
);
