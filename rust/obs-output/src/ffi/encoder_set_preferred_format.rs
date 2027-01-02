//! C ABI bridge; the encoder's fields go through their owner
//! ([`EncoderVideoRequest`], #7706).
use core::ffi::c_void;
use obs_core::ffi::encoder_video_request::EncoderVideoRequest;

/// # Safety
/// A non-null encoder must be live, with exclusive access to its preferred format.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_set_preferred_video_format(encoder: *mut c_void, format: u32) {
    // SAFETY: the caller's live encoder, or NULL.
    if let Some(mut request) = unsafe { EncoderVideoRequest::of_ptr(encoder) } {
        let mut stored = request.format();
        crate::encoder_set_preferred_format::set(Some((request.kind(), &mut stored)), format);
        request.set_format(stored);
    }
}
