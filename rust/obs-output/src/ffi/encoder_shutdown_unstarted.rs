//! The hidden `obs_encoder_shutdown_unstarted()` (#6193) over the live
//! adapter `libobs/obs-encoder-shutdown-unstarted-fields.c.h`, which keeps
//! every other field, `obs_output_needs_encoders()` and the
//! shutdown in C. The output list goes through its owner ([`EncoderOutputs`],
//! #7706), whose guard is the outputs mutex, and the init mutex through its guard
//! ([`EncoderInitLock`]).
use crate::encoder_shutdown_unstarted::{self as core, Encoder};
use ::core::ffi::c_void;
use ::core::ptr::NonNull;
use obs_core::ffi::encoder_init_lock::EncoderInitLock;
use obs_core::ffi::encoder_outputs::EncoderOutputs;
use obs_core::ffi::encoder_state::EncoderState;

unsafe extern "C" {
    fn obs_encoder_shutdown_unstarted_output_needs(output: *const c_void) -> bool;
    fn obs_encoder_shutdown_unstarted_shut_down(encoder: *mut c_void);
}

/// The caller's live encoder, never NULL.
struct Live {
    encoder: NonNull<c_void>,
    /// The output list, while the core holds its mutex.
    outputs: Option<EncoderOutputs>,
    /// The init mutex, while the core holds it.
    init: Option<EncoderInitLock>,
}

impl Live {
    /// The encoder's state flags.
    fn state(&self) -> EncoderState {
        // SAFETY: the caller's live encoder.
        unsafe { EncoderState::of(self.encoder) }
    }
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
        // SAFETY: the caller's live encoder, which outlives the value.
        match unsafe { EncoderInitLock::try_lock(self.encoder) } {
            Ok(init) => {
                self.init = Some(init);
                0
            }
            Err(error) => error,
        }
    }
    fn unlock_init(&mut self) {
        self.init = None;
    }
    fn active(&mut self) -> bool {
        self.state().active()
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
        self.state().initialized()
    }
    fn shut_down(&mut self) {
        // SAFETY: as in initialized(); obs_encoder_shutdown() expects the
        // init mutex held, as the original holds it.
        unsafe { obs_encoder_shutdown_unstarted_shut_down(self.encoder.as_ptr()) };
        self.state().set_initialized(false);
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
            init: None,
        });
    }
}
