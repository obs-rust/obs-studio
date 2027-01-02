//! The public getters of an encoder's state flags, which go through their owner
//! ([`EncoderState`], #7706).
use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::NonNull;
use obs_core::ffi::encoder_state::EncoderState;

unsafe extern "C" {
    fn blog(level: c_int, format: *const c_char, ...);
}

fn log(name: &'static CStr) {
    // SAFETY: literal format and static terminated function name.
    unsafe { blog(400, c"%s: Null 'encoder' parameter".as_ptr(), name.as_ptr()) }
}

/// # Safety
/// A non-null encoder is live during the call.
unsafe fn load(encoder: *const c_void, flag: impl FnOnce(&EncoderState) -> bool) -> Option<bool> {
    // SAFETY: the caller's live encoder.
    NonNull::new(encoder.cast_mut()).map(|encoder| flag(&unsafe { EncoderState::of(encoder) }))
}

/// # Safety
/// A non-null encoder must be live during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_active(encoder: *const c_void) -> bool {
    // SAFETY: the caller retains the encoder.
    crate::encoder_state_queries::active(unsafe { load(encoder, EncoderState::active) }, log)
}

/// # Safety
/// A non-null encoder must be live during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_paused(encoder: *const c_void) -> bool {
    // SAFETY: the caller retains the encoder.
    crate::encoder_state_queries::paused(unsafe { load(encoder, EncoderState::paused) }, log)
}
