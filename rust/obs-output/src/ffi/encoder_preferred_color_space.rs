//! C ABI bridge; the encoder's fields go through their owner
//! ([`EncoderVideoRequest`], #7706).
use core::ffi::c_void;
use obs_core::ffi::encoder_video_request::EncoderVideoRequest;

/// # Safety
/// A non-null encoder must remain live with readable type and space fields.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_get_preferred_color_space(encoder: *const c_void) -> u32 {
    // SAFETY: the caller's live encoder, or NULL.
    let request = unsafe { EncoderVideoRequest::of_ptr(encoder) };
    crate::encoder_preferred_color_space::get(
        request.map(|request| (request.kind(), request.color_space())),
    )
}
