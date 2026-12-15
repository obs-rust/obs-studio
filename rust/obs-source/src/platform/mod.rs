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
        #[target_feature(enable = "avx2")]
        fn add_plane_avx2(first: &mut [f32], other: &[f32]) {
            crate::audio_input::add_plane_scalar(first, other);
        }

        pub(crate) fn add_plane(first: &mut [f32], other: &[f32]) {
            if std::arch::is_x86_feature_detected!("avx2") {
                // SAFETY: the CPU has AVX2, checked on the line above.
                #[allow(unsafe_code)]
                unsafe {
                    add_plane_avx2(first, other);
                }
            } else {
                crate::audio_input::add_plane_scalar(first, other);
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

        pub(crate) fn add_plane(first: &mut [f32], other: &[f32]) {
            crate::audio_input::add_plane_scalar(first, other);
        }
    }
}
