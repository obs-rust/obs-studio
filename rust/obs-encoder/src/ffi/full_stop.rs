//! `full_stop()` (hidden, #6293) over the live adapter
//! `libobs/obs-encoder-full-stop-fields.c.h`, which keeps
//! `gpu_encode_available()`, the interleaved mutex,
//! `obs_output_active()`, `obs_output_force_stop()`, the output's packet
//! callback and `remove_connection()` in C. The output list and the callback
//! list go through their owners ([`EncoderOutputs`], [`EncoderCallbacks`]),
//! whose guards are the two mutexes, and so does the failure flag
//! ([`EncoderLoopState`], #7706).
use crate::full_stop::{Encoder, full_stop as stop};
use ::core::ffi::c_void;
use ::core::ptr::{NonNull, null_mut};
use obs_core::ffi::encoder_callbacks::EncoderCallbacks;
use obs_core::ffi::encoder_loop_state::EncoderLoopState;
use obs_core::ffi::encoder_outputs::EncoderOutputs;

unsafe extern "C" {
    fn obs_encoder_full_stop_entry_gpu_encode(encoder: *const c_void) -> bool;
    fn obs_encoder_full_stop_entry_output_active(output: *const c_void) -> bool;
    fn obs_encoder_full_stop_entry_force_stop(output: *mut c_void);
    fn obs_encoder_full_stop_entry_lock_interleaved(output: *mut c_void);
    fn obs_encoder_full_stop_entry_send_null_packet(output: *mut c_void);
    fn obs_encoder_full_stop_entry_unlock_interleaved(output: *mut c_void);
    fn obs_encoder_full_stop_entry_remove_connection(encoder: *mut c_void, shutdown: bool);
}

/// The caller's live encoder, as the C requires.
struct Live {
    encoder: *mut c_void,
    /// The output list, while the core holds its mutex.
    outputs: Option<EncoderOutputs>,
    /// The callback list, while the core holds its mutex.
    callbacks: Option<EncoderCallbacks>,
}

/// One of the encoder's outputs, read from its list under the outputs mutex.
#[derive(Clone, Copy)]
pub struct Output(*mut c_void);

// SAFETY (every method below): the pointer is the caller's live encoder,
// which stays alive for the call. Output indexes are below the count the
// core has just read under the outputs mutex, which it holds from
// `lock_outputs()` to `unlock_outputs()`; an output read from the list is
// one the encoder holds, live while the mutex is held, as in the C.
impl Encoder for Live {
    type Output = Output;
    fn gpu_encode_available(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_full_stop_entry_gpu_encode(self.encoder) }
    }
    fn set_gpu_encode_failed(&mut self) {
        if let Some(encoder) = NonNull::new(self.encoder) {
            // SAFETY: see the impl; only the atomic flag is used.
            unsafe { EncoderLoopState::of(encoder) }.set_gpu_encode_failed(true);
        }
    }
    fn lock_outputs(&mut self) {
        // SAFETY: see the impl; the encoder outlives the value, which
        // unlock_outputs() drops.
        self.outputs =
            NonNull::new(self.encoder).map(|encoder| unsafe { EncoderOutputs::lock(encoder) });
    }
    fn output_count(&mut self) -> usize {
        self.outputs.as_ref().map_or(0, EncoderOutputs::len)
    }
    fn output(&mut self, idx: usize) -> Output {
        // idx is below output_count(), so there is an output.
        let output = self.outputs.as_ref().and_then(|outputs| outputs.get(idx));
        Output(output.map_or(null_mut(), NonNull::as_ptr))
    }
    fn output_active(&mut self, output: Output) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_full_stop_entry_output_active(output.0) }
    }
    fn force_stop(&mut self, output: Output) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_full_stop_entry_force_stop(output.0) }
    }
    fn lock_interleaved(&mut self, output: Output) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_full_stop_entry_lock_interleaved(output.0) }
    }
    fn send_null_packet(&mut self, output: Output) {
        // SAFETY: see the impl; an output on an encoder is an encoded
        // output, whose type has a packet callback.
        unsafe { obs_encoder_full_stop_entry_send_null_packet(output.0) }
    }
    fn unlock_interleaved(&mut self, output: Output) {
        // SAFETY: see the impl; lock_interleaved() took the mutex.
        unsafe { obs_encoder_full_stop_entry_unlock_interleaved(output.0) }
    }
    fn unlock_outputs(&mut self) {
        self.outputs = None;
    }
    fn lock_callbacks(&mut self) {
        // SAFETY: see the impl; the encoder outlives the value, which
        // unlock_callbacks() drops.
        self.callbacks =
            NonNull::new(self.encoder).map(|encoder| unsafe { EncoderCallbacks::lock(encoder) });
    }
    fn free_callbacks(&mut self) {
        if let Some(list) = &self.callbacks {
            list.free();
        }
    }
    fn unlock_callbacks(&mut self) {
        self.callbacks = None;
    }
    fn remove_connection(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_full_stop_entry_remove_connection(self.encoder, false) }
    }
}

/// `void full_stop(struct obs_encoder *encoder)`.
///
/// # Safety
/// The encoder is NULL or live, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn full_stop(encoder: *mut c_void) {
    if encoder.is_null() {
        return;
    }
    stop(&mut Live {
        encoder,
        outputs: None,
        callbacks: None,
    });
}
