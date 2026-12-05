//! `obs_encoder_shutdown_unstarted()`
//! (`libobs/obs-encoder-shutdown-unstarted.c.h`, #6193).
//!
//! An output's end-capture thread calls it for every encoder of an output
//! that stopped before its data capture began (a stream that failed to
//! connect), so an encoder nothing needs gives back what it holds (an NVENC
//! session, for example).
//!
//! It only tries the encoder's `outputs_mutex`, then its `init_mutex`
//! ([`crate::encoder_bind::locked`]): when either is busy it returns at once
//! and the encoder stays initialized, releasing `outputs_mutex` when only the
//! second try failed. With both held, the encoder is needed when it is
//! active or one of its outputs still needs its encoders
//! (`obs_output_needs_encoders()`, asked in list order, stopping at the
//! first, the count read again before each); it is shut down and marked not
//! initialized when it is initialized and not needed
//! ([`crate::encoder_bind::shutdown_unstarted`]). Then `init_mutex` and
//! `outputs_mutex` are released, in that order.
//!
//! Every read and write of the encoder goes through [`Encoder`], in the
//! original's order, so the private layout stays in C.

/// One encoder, as the unstarted shutdown sees it.
pub trait Encoder {
    /// `pthread_mutex_trylock(&outputs_mutex)`.
    fn try_lock_outputs(&mut self) -> i32;
    /// `pthread_mutex_unlock(&outputs_mutex)`.
    fn unlock_outputs(&mut self);
    /// `pthread_mutex_trylock(&init_mutex)`.
    fn try_lock_init(&mut self) -> i32;
    /// `pthread_mutex_unlock(&init_mutex)`.
    fn unlock_init(&mut self);
    /// `encoder_active()`.
    fn active(&mut self) -> bool;
    /// `outputs.num`.
    fn output_count(&mut self) -> usize;
    /// `obs_output_needs_encoders(outputs.array[index])`.
    fn output_needs_encoders(&mut self, index: usize) -> bool;
    /// `initialized`.
    fn initialized(&mut self) -> bool;
    /// `obs_encoder_shutdown(encoder)`, then `initialized = false`.
    fn shut_down(&mut self);
}

/// `obs_encoder_shutdown_unstarted(encoder)`.
pub fn shutdown_unstarted<E: Encoder>(encoder: &mut E) {
    if !crate::encoder_bind::locked(encoder.try_lock_outputs()) {
        return;
    }
    if !crate::encoder_bind::locked(encoder.try_lock_init()) {
        encoder.unlock_outputs();
        return;
    }

    let mut needed = encoder.active();
    let mut index = 0;
    while !needed && index < encoder.output_count() {
        needed = encoder.output_needs_encoders(index);
        index += 1;
    }

    if crate::encoder_bind::shutdown_unstarted(encoder.initialized(), needed) {
        encoder.shut_down();
    }

    encoder.unlock_init();
    encoder.unlock_outputs();
}
