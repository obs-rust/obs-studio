//! Host conventions of the C that the safe cores follow, plus the `#323`
//! platform boundary for architecture-specific audio DSP SIMD kernels.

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

/// Whether the two-stream audio scalar fallback (`volume_mul::mul_data_scalar`)
/// walks 4-sample groups instead of a plain zip loop. Each is the form LLVM
/// turns into the faster loop on that target when no explicit SIMD kernel runs.
pub(crate) const GROUPED_AUDIO_LOOPS: bool = cfg!(target_arch = "x86_64");

// Runtime-dispatched 8-wide AVX2 (x86/x86_64) and unconditional 4-wide NEON
// (AArch64) kernels for `volume_mul`, `audio_input` and `transition_audio`
// (#3218, #3413, #6559, #6569, #6576).
// Every operation is non-FMA IEEE-754 single-precision, matching the scalar
// loops bit for bit.
cfg_select! {
    any(target_arch = "x86", target_arch = "x86_64") => {
        #[allow(unsafe_code)]
        mod audio_simd_x86;

        pub(crate) use audio_simd_x86::{
            add_plane, audio_simd_lanes, downmix_equal_planes, mix_add_slice, mul_block, mul_data,
            scale_stereo,
        };
    }
    target_arch = "aarch64" => {
        #[allow(unsafe_code)]
        mod audio_simd_aarch64;

        pub(crate) use audio_simd_aarch64::{
            add_plane, audio_simd_lanes, downmix_equal_planes, mix_add_slice, mul_block, mul_data,
            scale_stereo,
        };
    }
    _ => {
        pub(crate) fn audio_simd_lanes() -> usize {
            1
        }

        pub(crate) fn mul_block(out: &mut [f32], vol: f32) {
            crate::volume_mul::mul_block_scalar(out, vol);
        }

        pub(crate) fn mul_data(out: &mut [f32], vol: &[f32]) {
            crate::volume_mul::mul_data_scalar(out, vol);
        }

        pub(crate) fn scale_stereo(
            left: &mut [f32],
            left_gain: f32,
            right: &mut [f32],
            right_gain: f32,
        ) {
            crate::volume_mul::mul_block_scalar(left, left_gain);
            crate::volume_mul::mul_block_scalar(right, right_gain);
        }

        pub(crate) fn add_plane(first: &mut [f32], other: &[f32]) {
            crate::audio_input::add_plane_scalar(first, other);
        }

        pub(crate) fn downmix_equal_planes(
            first: &mut [f32],
            others: &mut [&mut [f32]],
            scale: f32,
        ) {
            for other in others.iter() {
                crate::audio_input::add_plane_scalar(first, other);
            }
            crate::volume_mul::mul_block_scalar(first, scale);
            for other in others.iter_mut() {
                crate::audio_input::copy_plane(first, other);
            }
        }

        pub(crate) fn mix_add_slice(out: &mut [f32], input: &[f32], gains: &[f32]) {
            crate::transition_audio::mix_add_slice_scalar(out, input, gains);
        }
    }
}
