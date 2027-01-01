//! The hidden `obs_encoder_shutdown_unstarted()` (#6193) over the live
//! adapter `libobs/obs-encoder-shutdown-unstarted-fields.c.h`, which keeps
//! every other field, the init mutex, `obs_output_needs_encoders()` and the
//! shutdown in C. The output list goes through its owner ([`EncoderOutputs`],
//! #7706), whose guard is the outputs mutex.
use crate::encoder_shutdown_unstarted::{self as core, Encoder};
use ::core::ffi::{c_int, c_void};
use ::core::ptr::NonNull;
use obs_core::ffi::encoder_outputs::EncoderOutputs;

unsafe extern "C" {
    fn obs_encoder_shutdown_unstarted_try_init(encoder: *mut c_void) -> c_int;
    fn obs_encoder_shutdown_unstarted_unlock_init(encoder: *mut c_void);
    fn obs_encoder_shutdown_unstarted_active(encoder: *const c_void) -> bool;
    fn obs_encoder_shutdown_unstarted_output_needs(output: *const c_void) -> bool;
    fn obs_encoder_shutdown_unstarted_initialized(encoder: *const c_void) -> bool;
    fn obs_encoder_shutdown_unstarted_shut_down(encoder: *mut c_void);
}

/// The caller's live encoder, never NULL.
struct Live {
    encoder: NonNull<c_void>,
    /// The output list, while the core holds its mutex.
    outputs: Option<EncoderOutputs>,
}

impl Encoder for Live {
    fn try_lock_outputs(&mut self) -> i32 {
        // SAFETY: the encoder is the caller's live one, and this thread does
        // not hold its outputs mutex.
        match unsafe { EncoderOutputs::try_lock(self.encoder) } {
            Ok(outputs) => {
                self.outputs = Some(outputs);
                0
            }
            Err(error) => error,
        }
    }
    fn unlock_outputs(&mut self) {
        self.outputs = None;
    }
    fn try_lock_init(&mut self) -> i32 {
        // SAFETY: as in try_lock_outputs(), for the init mutex.
        unsafe { obs_encoder_shutdown_unstarted_try_init(self.encoder.as_ptr()) }
    }
    fn unlock_init(&mut self) {
        // SAFETY: as in try_lock_outputs(); try_lock_init() took the mutex on
        // this thread.
        unsafe { obs_encoder_shutdown_unstarted_unlock_init(self.encoder.as_ptr()) }
    }
    fn active(&mut self) -> bool {
        // SAFETY: as in try_lock_outputs(); the adapter loads the atomic
        // flag.
        unsafe { obs_encoder_shutdown_unstarted_active(self.encoder.as_ptr()) }
    }
    fn output_count(&mut self) -> usize {
        self.outputs.as_ref().map_or(0, EncoderOutputs::len)
    }
    fn output_needs_encoders(&mut self, index: usize) -> bool {
        let output = self.outputs.as_ref().and_then(|outputs| outputs.get(index));
        // SAFETY: an output in the encoder's list is live while the outputs
        // mutex is held.
        output.is_some_and(|output| unsafe {
            obs_encoder_shutdown_unstarted_output_needs(output.as_ptr())
        })
    }
    fn initialized(&mut self) -> bool {
        // SAFETY: as in try_lock_outputs(); the init mutex is held.
        unsafe { obs_encoder_shutdown_unstarted_initialized(self.encoder.as_ptr()) }
    }
    fn shut_down(&mut self) {
        // SAFETY: as in initialized(); obs_encoder_shutdown() expects the
        // init mutex held, as the original holds it.
        unsafe { obs_encoder_shutdown_unstarted_shut_down(self.encoder.as_ptr()) }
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
    if let Some(encoder) = NonNull::new(encoder) {
        core::shutdown_unstarted(&mut Live {
            encoder,
            outputs: None,
        });
    }
}
