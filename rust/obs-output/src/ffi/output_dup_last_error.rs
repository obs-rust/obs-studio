//! `dup_last_error()` (hidden, #6725) over the real private C fields: the
//! output's own error slot and its video and audio encoder slots (the
//! adapters `obs_output_get_last_error()` reads through), and the
//! encoder's locked copy behind the live adapter
//! `libobs/obs-output-dup-last-error-fields.c.h`. libobs reaches it as
//! `obs_output_dup_last_error()`, through that file's inline forwarder.
use crate::output_dup_last_error::dup_last_error;
use crate::output_get_last_error::LastErrorFields;
use core::ffi::{CStr, c_char, c_void};
use core::ptr::NonNull;
use obs_util::ffi::bmem::bmemdup;

unsafe extern "C" {
    fn obs_output_last_error_fields(output: *mut c_void) -> *mut *mut c_char;
    fn obs_output_video_encoder_getter_at(output: *const c_void, idx: usize) -> *mut c_void;
    fn obs_output_encoder_getters_audio_at(output: *const c_void, idx: usize) -> *mut c_void;
    fn obs_output_dup_last_error_encoder(encoder: *mut c_void) -> *mut c_char;
}

/// The caller's output, live and non-NULL.
struct Live(*mut c_void);

impl LastErrorFields for Live {
    type Encoder = NonNull<c_void>;
    /// A copy the caller frees with `bfree()`.
    type Error = NonNull<c_char>;
    fn own(&mut self) -> Option<NonNull<c_char>> {
        // SAFETY: the output is live; the adapter returns the address of its
        // error field, read without a lock, as in C.
        let message = unsafe { *obs_output_last_error_fields(self.0) };
        if message.is_null() {
            return None;
        }
        // SAFETY: a non-NULL error is a NUL-terminated string the output
        // owns for the call; `bstrdup()`'s copy, terminator included.
        let bytes = unsafe { CStr::from_ptr(message) }.to_bytes_with_nul();
        // SAFETY: readable bytes; bmemdup allocates through bmem.
        NonNull::new(unsafe { bmemdup(bytes.as_ptr().cast(), bytes.len()) }.cast())
    }
    fn video(&mut self, idx: usize) -> Option<NonNull<c_void>> {
        // SAFETY: the core asks only below MAX_OUTPUT_VIDEO_ENCODERS.
        NonNull::new(unsafe { obs_output_video_encoder_getter_at(self.0, idx) })
    }
    fn audio(&mut self, idx: usize) -> Option<NonNull<c_void>> {
        // SAFETY: the core asks only below MAX_OUTPUT_AUDIO_ENCODERS.
        NonNull::new(unsafe { obs_output_encoder_getters_audio_at(self.0, idx) })
    }
    fn encoder_error(&mut self, encoder: NonNull<c_void>) -> Option<NonNull<c_char>> {
        // SAFETY: a slot of the live output holds this encoder; the adapter
        // copies its error under its last_error_mutex.
        NonNull::new(unsafe { obs_output_dup_last_error_encoder(encoder.as_ptr()) })
    }
}

/// `static char *dup_last_error(struct obs_output *output)`.
///
/// # Safety
/// As for the C function: `output` is a live output, and the encoders in
/// its slots stay live for the call. The caller frees the result with
/// `bfree()`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_dup_last_error(output: *mut c_void) -> *mut c_char {
    dup_last_error(&mut Live(output)).map_or(core::ptr::null_mut(), NonNull::as_ptr)
}
