//! `full_stop()` (`libobs/obs-encoder-full-stop.c.h`, #6293): what an encode
//! error does to an encoder. `send_off_encoder_packet()` runs it when a
//! plugin's encode fails, and the GPU encode thread when a texture encode
//! fails.
//!
//! A texture encoder (`gpu_encode_available()`) is flagged as failed first,
//! before its outputs can stop it. Any other encoder has its callbacks freed
//! under the callbacks mutex before any of its outputs stops (#6381): a
//! forced stop of an output that never got a packet ends its capture on a
//! thread (#3739), and that thread's `obs_encoder_stop()` would otherwise
//! remove the last callback and shut the encoder down while this stop
//! disconnects it too. Then, under the outputs mutex, each output of the
//! encoder that is active is force-stopped and gets one NULL packet under its
//! interleaved mutex; an inactive output is passed, since a forced stop of an
//! output that never began capture leaves its stopping event unsignalled.
//! The loop re-reads the output count before each output, as the C does. A
//! texture encoder ends there: disconnecting it waits for the GPU encode
//! thread, which may be this thread, so its outputs stop it when they end
//! capture. Any other encoder is disconnected without the plugin's shutdown
//! (`remove_connection(encoder, false)`).
//!
//! Every read and write goes through [`Encoder`], in the C's order, so the
//! private layout, the mutexes, the outputs and the disconnect stay in C.

/// One encoder that failed to encode, as the stop sees it.
pub trait Encoder {
    /// One of the encoder's outputs.
    type Output: Copy;
    /// `gpu_encode_available(encoder)`.
    fn gpu_encode_available(&mut self) -> bool;
    /// `os_atomic_set_bool(&encoder->gpu_encode_failed, true)`.
    fn set_gpu_encode_failed(&mut self);
    /// `pthread_mutex_lock(&encoder->outputs_mutex)`.
    fn lock_outputs(&mut self);
    /// `encoder->outputs.num`.
    fn output_count(&mut self) -> usize;
    /// `encoder->outputs.array[idx]`.
    fn output(&mut self, idx: usize) -> Self::Output;
    /// `obs_output_active(output)`.
    fn output_active(&mut self, output: Self::Output) -> bool;
    /// `obs_output_force_stop(output)`.
    fn force_stop(&mut self, output: Self::Output);
    /// `pthread_mutex_lock(&output->interleaved_mutex)`.
    fn lock_interleaved(&mut self, output: Self::Output);
    /// `output->info.encoded_packet(output->context.data, NULL)`.
    fn send_null_packet(&mut self, output: Self::Output);
    /// `pthread_mutex_unlock(&output->interleaved_mutex)`.
    fn unlock_interleaved(&mut self, output: Self::Output);
    /// `pthread_mutex_unlock(&encoder->outputs_mutex)`.
    fn unlock_outputs(&mut self);
    /// `pthread_mutex_lock(&encoder->callbacks_mutex)`.
    fn lock_callbacks(&mut self);
    /// `da_free(encoder->callbacks)`.
    fn free_callbacks(&mut self);
    /// `pthread_mutex_unlock(&encoder->callbacks_mutex)`.
    fn unlock_callbacks(&mut self);
    /// `remove_connection(encoder, false)`.
    fn remove_connection(&mut self);
}

/// `full_stop(encoder)` for a non-NULL encoder (the C does nothing for
/// NULL).
pub fn full_stop<E: Encoder>(encoder: &mut E) {
    let gpu_encode = encoder.gpu_encode_available();
    if gpu_encode {
        encoder.set_gpu_encode_failed();
    }

    if !gpu_encode {
        encoder.lock_callbacks();
        encoder.free_callbacks();
        encoder.unlock_callbacks();
    }

    encoder.lock_outputs();
    // The C loop re-reads the count before each output.
    let mut idx = 0;
    while idx < encoder.output_count() {
        let output = encoder.output(idx);
        idx += 1;
        if !encoder.output_active(output) {
            continue;
        }
        encoder.force_stop(output);
        encoder.lock_interleaved(output);
        encoder.send_null_packet(output);
        encoder.unlock_interleaved(output);
    }
    encoder.unlock_outputs();

    if gpu_encode {
        return;
    }

    encoder.remove_connection();
}
