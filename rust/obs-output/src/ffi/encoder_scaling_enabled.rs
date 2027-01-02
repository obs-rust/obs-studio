//! C ABI bridge; the scaled size goes through its owner
//! ([`EncoderVideoRequest`], #7706).
use crate::encoder_scaling_enabled;
use core::ffi::{CStr, c_char, c_int, c_void};
use obs_core::ffi::encoder_video_request::EncoderVideoRequest;

unsafe extern "C" {
    fn blog(level: c_int, format: *const c_char, ...);
}

fn null_log(function: &'static CStr, parameter: &'static CStr) {
    // SAFETY: static NUL-terminated strings match the printf format.
    unsafe {
        blog(
            400,
            c"%s: Null '%s' parameter".as_ptr(),
            function.as_ptr(),
            parameter.as_ptr(),
        )
    };
}

/// # Safety
/// A non-null encoder must remain live with readable scaled dimensions for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_scaling_enabled(encoder: *const c_void) -> bool {
    // SAFETY: the caller's live encoder, or NULL.
    let request = unsafe { EncoderVideoRequest::of_ptr(encoder) };
    encoder_scaling_enabled::get(request.map(|request| request.scaled_size()), null_log)
}
