//! The hidden `obs_encoder_shutdown_unstarted()` (#6193) over the live
//! adapter `libobs/obs-encoder-shutdown-unstarted-fields.c.h`, which keeps
//! every field, both mutexes, the reads of the output list,
//! `obs_output_needs_encoders()` and the shutdown in C.
use crate::encoder_shutdown_unstarted::{self as core, Encoder};
use ::core::ffi::{c_int, c_void};

unsafe extern "C" {
    fn obs_encoder_shutdown_unstarted_try_outputs(encoder: *mut c_void) -> c_int;
    fn obs_encoder_shutdown_unstarted_unlock_outputs(encoder: *mut c_void);
    fn obs_encoder_shutdown_unstarted_try_init(encoder: *mut c_void) -> c_int;
    fn obs_encoder_shutdown_unstarted_unlock_init(encoder: *mut c_void);
    fn obs_encoder_shutdown_unstarted_active(encoder: *const c_void) -> bool;
    fn obs_encoder_shutdown_unstarted_outputs(encoder: *const c_void) -> usize;
    fn obs_encoder_shutdown_unstarted_output_needs(encoder: *const c_void, index: usize) -> bool;
    fn obs_encoder_shutdown_unstarted_initialized(encoder: *const c_void) -> bool;
    fn obs_encoder_shutdown_unstarted_shut_down(encoder: *mut c_void);
}

/// The caller's live encoder, never NULL.
struct Live(*mut c_void);

impl Encoder for Live {
    fn try_lock_outputs(&mut self) -> i32 {
        // SAFETY: the encoder is the caller's live one; the adapter tries
        // its outputs mutex.
        unsafe { obs_encoder_shutdown_unstarted_try_outputs(self.0) }
    }
    fn unlock_outputs(&mut self) {
        // SAFETY: as in try_lock_outputs(); the try took the mutex on this
        // thread.
        unsafe { obs_encoder_shutdown_unstarted_unlock_outputs(self.0) }
    }
    fn try_lock_init(&mut self) -> i32 {
        // SAFETY: as in try_lock_outputs(), for the init mutex.
        unsafe { obs_encoder_shutdown_unstarted_try_init(self.0) }
    }
    fn unlock_init(&mut self) {
        // SAFETY: as in unlock_outputs(), for the init mutex.
        unsafe { obs_encoder_shutdown_unstarted_unlock_init(self.0) }
    }
    fn active(&mut self) -> bool {
        // SAFETY: as in try_lock_outputs(); the adapter loads the atomic
        // flag.
        unsafe { obs_encoder_shutdown_unstarted_active(self.0) }
    }
    fn output_count(&mut self) -> usize {
        // SAFETY: as in try_lock_outputs(); the outputs mutex is held.
        unsafe { obs_encoder_shutdown_unstarted_outputs(self.0) }
    }
    fn output_needs_encoders(&mut self, index: usize) -> bool {
        // SAFETY: as in output_count(); the core passes an index below the
        // count it just read under the same lock.
        unsafe { obs_encoder_shutdown_unstarted_output_needs(self.0, index) }
    }
    fn initialized(&mut self) -> bool {
        // SAFETY: as in try_lock_outputs(); the init mutex is held.
        unsafe { obs_encoder_shutdown_unstarted_initialized(self.0) }
    }
    fn shut_down(&mut self) {
        // SAFETY: as in initialized(); obs_encoder_shutdown() expects the
        // init mutex held, as the original holds it.
        unsafe { obs_encoder_shutdown_unstarted_shut_down(self.0) }
    }
}

/// `void obs_encoder_shutdown_unstarted(obs_encoder_t *encoder)`, hidden:
/// an output's end-capture thread calls it.
///
/// # Safety
/// The encoder is live and non-NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_shutdown_unstarted(encoder: *mut c_void) {
    crate::ffi::audio_encoder_worker::reap_pending_joins();
    core::shutdown_unstarted(&mut Live(encoder));
}
