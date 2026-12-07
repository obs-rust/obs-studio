//! `obs_encoder_shutdown()` (`libobs/obs-encoder-shutdown.c.h`, #6274): the
//! end of an encoder's plugin instance, run by the initializer before it
//! creates a new one, by `remove_connection()`,
//! `obs_encoder_shutdown_unstarted()` and `obs_encoder_unbind_video()`.
//!
//! Under the init mutex, an encoder with plugin data has the plugin's
//! destroy run on it; then the data is dropped, the timing state is reset
//! (first packet, offset, start timestamp, frame rate divisor counter and
//! GPU encode failure), the encoder's GPU-rescaled mix is released, and
//! every paired encoder's weak reference is released and the list freed. The
//! mix release walks the core's mixes under the mixes mutex, by index while
//! re-reading the list's length: a mix that is not the encoder's is passed,
//! the encoder's mix that is not encoder-only ends the walk, and the
//! encoder's encoder-only mix gives the encoder back its original video and
//! loses one reference, and when that was the last it is erased and freed
//! (the walk then goes on at the next index, past the mix the erase moved
//! there, as the C does). With or without data, the last error is cleared
//! before the init mutex is released.
//!
//! Every read and write goes through [`Encoder`], in the original's order,
//! so the private layout, the mutexes, the mixes, the plugin call and the
//! weak releases stay in C.

/// What the GPU rescale decision (`obs_encoder_gpu_rescale_release_step()`)
/// says about one mix of the walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MixStep {
    /// Not the encoder's mix: the next one.
    Skip,
    /// The encoder's mix, but not an encoder-only one: the walk ends.
    Stop,
    /// The encoder's encoder-only mix: back to the original video, and the
    /// mix loses one reference.
    Drop,
}

/// One encoder being shut down, as the shutdown sees it.
pub trait Encoder {
    /// `pthread_mutex_lock(&encoder->init_mutex)`.
    fn lock_init(&mut self);
    /// `encoder->context.data` is not NULL.
    fn has_data(&mut self) -> bool;
    /// `encoder->info.destroy(encoder->context.data)`.
    fn plugin_destroy(&mut self);
    /// `encoder->context.data = NULL`.
    fn clear_data(&mut self);
    /// `first_received`, `offset_usec`, `start_ts_set`, `start_ts`,
    /// `frame_rate_divisor_counter` and `gpu_encode_failed` back to false
    /// or 0, in that order.
    fn reset_timing(&mut self);
    /// `pthread_mutex_lock(&obs->video.mixes_mutex)`.
    fn lock_mixes(&mut self);
    /// `obs->video.mixes.num`.
    fn mix_count(&mut self) -> usize;
    /// `obs_encoder_gpu_rescale_release_step()` for mix `idx`.
    fn mix_step(&mut self, idx: usize) -> MixStep;
    /// `encoder_set_video(encoder, encoder->original_video)`.
    fn restore_original_video(&mut self);
    /// Mix `idx` loses one encoder reference
    /// (`obs_encoder_gpu_rescale_release_refs()`); true when it was the
    /// last.
    fn release_mix_ref(&mut self, idx: usize) -> bool;
    /// `da_erase(obs->video.mixes, idx)`, then `obs_free_video_mix(mix)`.
    fn erase_mix(&mut self, idx: usize);
    /// `pthread_mutex_unlock(&obs->video.mixes_mutex)`.
    fn unlock_mixes(&mut self);
    /// `encoder->paired_encoders.num`.
    fn paired_count(&mut self) -> usize;
    /// `obs_weak_encoder_release(encoder->paired_encoders.array[idx])`.
    fn release_paired(&mut self, idx: usize);
    /// `da_free(encoder->paired_encoders)`.
    fn free_paired(&mut self);
    /// `obs_encoder_set_last_error(encoder, NULL)`.
    fn clear_last_error(&mut self);
    /// `pthread_mutex_unlock(&encoder->init_mutex)`.
    fn unlock_init(&mut self);
}

/// `maybe_clear_encoder_core_video_mix(encoder)`.
fn release_video_mix<E: Encoder>(encoder: &mut E) {
    encoder.lock_mixes();
    // The C loop re-reads the length before each mix.
    let mut idx = 0;
    while idx < encoder.mix_count() {
        match encoder.mix_step(idx) {
            MixStep::Skip => {}
            MixStep::Stop => break,
            MixStep::Drop => {
                encoder.restore_original_video();
                if encoder.release_mix_ref(idx) {
                    encoder.erase_mix(idx);
                }
            }
        }
        idx += 1;
    }
    encoder.unlock_mixes();
}

/// `obs_encoder_shutdown(encoder)`.
pub fn shutdown<E: Encoder>(encoder: &mut E) {
    encoder.lock_init();
    if encoder.has_data() {
        encoder.plugin_destroy();
        encoder.clear_data();
        encoder.reset_timing();
        release_video_mix(encoder);

        // The C loop re-reads the length before each paired encoder.
        let mut idx = 0;
        while idx < encoder.paired_count() {
            encoder.release_paired(idx);
            idx += 1;
        }
        encoder.free_paired();
    }
    encoder.clear_last_error();
    encoder.unlock_init();
}
