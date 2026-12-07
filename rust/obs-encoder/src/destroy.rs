//! `obs_encoder_destroy()` (`libobs/obs-encoder-destroy.c.h`, #6271): the
//! last step of an encoder's life, run by its last `obs_encoder_release()`
//! and by the failure path of `create_encoder()`.
//!
//! A NULL encoder does nothing. Otherwise, under the outputs mutex, every
//! output the encoder still lists loses it (without the active check, since
//! the output may still be running), walking the list by index while
//! re-reading its length each time, and the list is freed. Then the encoder
//! logs its "destroyed" debug line and leaves its group, its audio buffers
//! are freed, and the plugin's destroy runs, only with plugin data (an
//! encoder that was never initialized, or whose type is not registered, has
//! none). Last come the frees: the callbacks, the regions of interest, the
//! packet times, the six mutexes, the context (which also takes the encoder
//! off the core list), an owned type id, the last error, the frame rate
//! divisor override and the encoder itself.
//!
//! Every read and write goes through [`Encoder`], in the original's order,
//! so the private layout, the lists, the plugin call and every free stay in
//! C.

/// One encoder being destroyed, as the destroy sees it.
pub trait Encoder {
    /// The encoder pointer is NULL.
    fn is_null(&mut self) -> bool;
    /// `pthread_mutex_lock(&encoder->outputs_mutex)`.
    fn lock_outputs(&mut self);
    /// `encoder->outputs.num`.
    fn output_count(&mut self) -> usize;
    /// `obs_output_remove_encoder_internal(encoder->outputs.array[idx],
    /// encoder)`.
    fn remove_from_output(&mut self, idx: usize);
    /// `da_free(encoder->outputs)`.
    fn free_outputs(&mut self);
    /// `pthread_mutex_unlock(&encoder->outputs_mutex)`.
    fn unlock_outputs(&mut self);
    /// `blog(LOG_DEBUG, "encoder '%s' destroyed", name)`.
    fn log_destroyed(&mut self);
    /// `obs_encoder_set_group(encoder, NULL)`.
    fn leave_group(&mut self);
    /// `free_audio_buffers(encoder)`.
    fn free_audio_buffers(&mut self);
    /// `encoder->context.data` is not NULL.
    fn has_data(&mut self) -> bool;
    /// `encoder->info.destroy(encoder->context.data)`.
    fn plugin_destroy(&mut self);
    /// `da_free(encoder->callbacks)`.
    fn free_callbacks(&mut self);
    /// `da_free(encoder->roi)`.
    fn free_roi(&mut self);
    /// `da_free(encoder->encoder_packet_times)`.
    fn free_packet_times(&mut self);
    /// The init, callbacks, outputs, pause, ROI and last error mutexes,
    /// destroyed in that order.
    fn destroy_mutexes(&mut self);
    /// `obs_context_data_free(&encoder->context)`.
    fn free_context(&mut self);
    /// `encoder->owns_info_id`.
    fn owns_info_id(&mut self) -> bool;
    /// `bfree(encoder->info.id)`.
    fn free_info_id(&mut self);
    /// `encoder->last_error_message` is not NULL.
    fn has_last_error(&mut self) -> bool;
    /// `bfree(encoder->last_error_message)`.
    fn free_last_error(&mut self);
    /// `encoder->fps_override` is not NULL.
    fn has_fps_override(&mut self) -> bool;
    /// `video_output_free_frame_rate_divisor(encoder->fps_override)`.
    fn free_fps_override(&mut self);
    /// `bfree(encoder)`.
    fn free_encoder(&mut self);
}

/// `obs_encoder_destroy(encoder)`.
pub fn destroy<E: Encoder>(encoder: &mut E) {
    if encoder.is_null() {
        return;
    }

    encoder.lock_outputs();
    // The C loop re-reads the length before each output.
    let mut idx = 0;
    while idx < encoder.output_count() {
        encoder.remove_from_output(idx);
        idx += 1;
    }
    encoder.free_outputs();
    encoder.unlock_outputs();

    encoder.log_destroyed();
    encoder.leave_group();
    encoder.free_audio_buffers();

    if encoder.has_data() {
        encoder.plugin_destroy();
    }
    encoder.free_callbacks();
    encoder.free_roi();
    encoder.free_packet_times();
    encoder.destroy_mutexes();
    encoder.free_context();
    if encoder.owns_info_id() {
        encoder.free_info_id();
    }
    if encoder.has_last_error() {
        encoder.free_last_error();
    }
    if encoder.has_fps_override() {
        encoder.free_fps_override();
    }
    encoder.free_encoder();
}
