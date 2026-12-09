//! Architecture-specific SIMD sample conversion boundary (`#323` platform boundary).
//!
//! All `#[cfg(target_arch = ...)]` selection is confined to this single `cfg_select!`.

cfg_select! {
    target_arch = "x86_64" => {
        #[allow(unsafe_code)]
        mod x86_64;
        pub(crate) use x86_64::{
            f32_to_float32_lsb, f32_to_int16_lsb, f32_to_int24_lsb, f32_to_int32_lsb,
            f32_to_int32_lsb16, f32_to_int32_lsb24, float32_lsb_to_f32, int16_lsb_to_f32,
            int24_lsb_to_f32, int32_lsb_to_f32, int32_lsb16_to_f32, int32_lsb24_to_f32,
        };
    }
    target_arch = "aarch64" => {
        #[allow(unsafe_code)]
        mod aarch64;
        pub(crate) use aarch64::{
            f32_to_float32_lsb, f32_to_int16_lsb, f32_to_int24_lsb, f32_to_int32_lsb,
            f32_to_int32_lsb16, f32_to_int32_lsb24, float32_lsb_to_f32, int16_lsb_to_f32,
            int24_lsb_to_f32, int32_lsb_to_f32, int32_lsb16_to_f32, int32_lsb24_to_f32,
        };
    }
    _ => {
        mod generic;
        pub(crate) use generic::{
            f32_to_float32_lsb, f32_to_int16_lsb, f32_to_int24_lsb, f32_to_int32_lsb,
            f32_to_int32_lsb16, f32_to_int32_lsb24, float32_lsb_to_f32, int16_lsb_to_f32,
            int24_lsb_to_f32, int32_lsb_to_f32, int32_lsb16_to_f32, int32_lsb24_to_f32,
        };
    }
}
