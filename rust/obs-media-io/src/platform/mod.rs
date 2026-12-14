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

        /// Eight pixels per AVX2 iteration, so only an even block count can
        /// use it, and the rows must not overlap: the AVX2 store order differs
        /// from the C's per-block order when a linesize is under eight bytes.
        /// Everything else stays on the SSE2 path.
        #[inline]
        fn avx2_available(blocks: usize, stride: usize) -> bool {
            #[cfg(test)]
            FORMAT_DISPATCHES.set(FORMAT_DISPATCHES.get() + 1);
            blocks >= 2
                && blocks.is_multiple_of(2)
                && stride >= 8
                && std::arch::is_x86_feature_detected!("avx2")
        }

        #[allow(unsafe_code)] // the AVX2 call is behind the feature check
        pub(crate) fn compress_uyvx_to_i420_rows(
            line1: &[u8],
            line2: &[u8],
            luma: &mut [u8],
            u_row: &mut [u8],
            v_row: &mut [u8],
            blocks: usize,
            lum_stride: usize,
        ) {
            if avx2_available(blocks, lum_stride) {
                // SAFETY: the CPU has AVX2, `blocks` is even, and the rows
                // do not overlap.
                unsafe {
                    format_conversion_avx2::compress_uyvx_to_i420_rows(
                        line1, line2, luma, u_row, v_row, blocks, lum_stride,
                    );
                }
            } else {
                format_conversion_x86::compress_uyvx_to_i420_rows(
                    line1, line2, luma, u_row, v_row, blocks, lum_stride,
                );
            }
        }

        #[allow(unsafe_code)] // the AVX2 call is behind the feature check
        pub(crate) fn compress_uyvx_to_nv12_rows(
            line1: &[u8],
            line2: &[u8],
            luma: &mut [u8],
            chroma_row: &mut [u8],
            blocks: usize,
            lum_stride: usize,
        ) {
            if avx2_available(blocks, lum_stride) {
                // SAFETY: the CPU has AVX2, `blocks` is even, and the rows
                // do not overlap.
                unsafe {
                    format_conversion_avx2::compress_uyvx_to_nv12_rows(
                        line1,
                        line2,
                        luma,
                        chroma_row,
                        blocks,
                        lum_stride,
                    );
                }
            } else {
                format_conversion_x86::compress_uyvx_to_nv12_rows(
                    line1,
                    line2,
                    luma,
                    chroma_row,
                    blocks,
                    lum_stride,
                );
            }
        }

        #[allow(unsafe_code)] // the AVX2 call is behind the feature check
        pub(crate) fn convert_uyvx_to_i444_rows(
            line1: &[u8],
            line2: &[u8],
            luma: &mut [u8],
            u_row: &mut [u8],
            v_row: &mut [u8],
            blocks: usize,
            stride: usize,
        ) {
            if avx2_available(blocks, stride) {
                // SAFETY: the CPU has AVX2, `blocks` is even, and the rows
                // do not overlap.
                unsafe {
                    format_conversion_avx2::convert_uyvx_to_i444_rows(
                        line1, line2, luma, u_row, v_row, blocks, stride,
                    );
                }
            } else {
                format_conversion_x86::convert_uyvx_to_i444_rows(
                    line1, line2, luma, u_row, v_row, blocks, stride,
                );
            }
        }

        /// Four pairs (eight pixels) per AVX2 iteration; a shorter row, and
        /// a host without AVX2, take the scalar row.
        #[inline]
        fn avx2_row_available(width_d2: usize) -> bool {
            #[cfg(test)]
            FORMAT_DISPATCHES.set(FORMAT_DISPATCHES.get() + 1);
            width_d2 >= 4 && std::arch::is_x86_feature_detected!("avx2")
        }

        #[allow(unsafe_code)] // the AVX2 call is behind the feature check
        pub(crate) fn decompress_420_row(
            luma: &[u8],
            u_row: &[u8],
            v_row: &[u8],
            out: &mut [u8],
            width_d2: usize,
        ) {
            if avx2_row_available(width_d2) {
                // SAFETY: the CPU has AVX2, and each row covers the bytes
                // the kernel reads and writes.
                unsafe {
                    format_conversion_avx2::decompress_420_row(luma, u_row, v_row, out, width_d2);
                }
            } else {
                crate::format_conversion::decompress_420_row_scalar(
                    luma, u_row, v_row, out, width_d2,
                );
            }
        }

        #[allow(unsafe_code)] // the AVX2 call is behind the feature check
        pub(crate) fn decompress_nv12_row(
            luma: &[u8],
            uv_row: &[u8],
            out: &mut [u8],
            width_d2: usize,
        ) {
            if avx2_row_available(width_d2) {
                // SAFETY: as `decompress_420_row`.
                unsafe {
                    format_conversion_avx2::decompress_nv12_row(luma, uv_row, out, width_d2);
                }
            } else {
                crate::format_conversion::decompress_nv12_row_scalar(luma, uv_row, out, width_d2);
            }
        }

        #[allow(unsafe_code)] // the AVX2 call is behind the feature check
        pub(crate) fn decompress_422_row(
            input: &[u8],
            out: &mut [u8],
            width_d2: usize,
            leading_lum: bool,
        ) {
            if avx2_row_available(width_d2) {
                // SAFETY: as `decompress_420_row`.
                unsafe {
                    format_conversion_avx2::decompress_422_row(
                        input,
                        out,
                        width_d2,
                        leading_lum,
                    );
                }
            } else {
                crate::format_conversion::decompress_422_row_scalar(
                    input,
                    out,
                    width_d2,
                    leading_lum,
                );
            }
        }
    }
    _ => {
        pub(crate) use crate::format_conversion::{
            compress_uyvx_to_i420_scalar as compress_uyvx_to_i420_rows,
            compress_uyvx_to_nv12_scalar as compress_uyvx_to_nv12_rows,
            convert_uyvx_to_i444_scalar as convert_uyvx_to_i444_rows,
            decompress_420_row_scalar as decompress_420_row,
            decompress_422_row_scalar as decompress_422_row,
            decompress_nv12_row_scalar as decompress_nv12_row,
        };
    }
}
