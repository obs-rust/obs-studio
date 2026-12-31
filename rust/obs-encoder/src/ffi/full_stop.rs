//! `full_stop()` (hidden, #6293) over the live adapter
//! `libobs/obs-encoder-full-stop-fields.c.h`, which keeps
//! `gpu_encode_available()`, the failure flag, the outputs and interleaved
//! mutexes, the output list, `obs_output_active()`,
//! `obs_output_force_stop()`, the output's packet callback and
//! `remove_connection()` in C. The callback list goes through its owner
//! ([`EncoderCallbacks`]), whose guard is the callbacks mutex.
use crate::full_stop::{Encoder, full_stop as stop};
use ::core::ffi::c_void;
use ::core::ptr::NonNull;
use obs_core::ffi::encoder_callbacks::EncoderCallbacks;

unsafe extern "C" {
    fn obs_encoder_full_stop_entry_gpu_encode(encoder: *const c_void) -> bool;
    fn obs_encoder_full_stop_entry_set_gpu_failed(encoder: *mut c_void);
    fn obs_encoder_full_stop_entry_lock_outputs(encoder: *mut c_void);
    fn obs_encoder_full_stop_entry_unlock_outputs(encoder: *mut c_void);
    fn obs_encoder_full_stop_entry_output_count(encoder: *const c_void) -> usize;
    fn obs_encoder_full_stop_entry_output(encoder: *const c_void, idx: usize) -> *mut c_void;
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
        // SAFETY: see the impl.
        unsafe { obs_encoder_full_stop_entry_set_gpu_failed(self.encoder) }
    }
    fn lock_outputs(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_full_stop_entry_lock_outputs(self.encoder) }
    }
    fn output_count(&mut self) -> usize {
        // SAFETY: see the impl; lock_outputs() took the mutex.
        unsafe { obs_encoder_full_stop_entry_output_count(self.encoder) }
    }
    fn output(&mut self, idx: usize) -> Output {
        // SAFETY: see the impl; idx is below output_count().
        Output(unsafe { obs_encoder_full_stop_entry_output(self.encoder, idx) })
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
        // SAFETY: see the impl; lock_outputs() took the mutex.
        unsafe { obs_encoder_full_stop_entry_unlock_outputs(self.encoder) }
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
        callbacks: None,
    });
}
