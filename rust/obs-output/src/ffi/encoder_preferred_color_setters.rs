//! C ABI bridge; the encoder's fields go through their owner
//! ([`EncoderVideoRequest`], #7706).
use core::ffi::c_void;
use obs_core::ffi::encoder_video_request::EncoderVideoRequest;

/// # Safety
/// A non-null encoder must be live, with exclusive access to its preferred color space.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_set_preferred_color_space(encoder: *mut c_void, space: u32) {
    // SAFETY: the caller's live encoder, or NULL.
    if let Some(mut request) = unsafe { EncoderVideoRequest::of_ptr(encoder) } {
        let mut stored = request.color_space();
        crate::encoder_preferred_color_setters::set(Some((request.kind(), &mut stored)), space);
        request.set_color_space(stored);
    }
}

/// # Safety
/// A non-null encoder must be live, with exclusive access to its preferred range.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_set_preferred_range(encoder: *mut c_void, range: u32) {
    // SAFETY: the caller's live encoder, or NULL.
    if let Some(mut request) = unsafe { EncoderVideoRequest::of_ptr(encoder) } {
        let mut stored = request.range();
        crate::encoder_preferred_color_setters::set(Some((request.kind(), &mut stored)), range);
        request.set_range(stored);
    }
}
