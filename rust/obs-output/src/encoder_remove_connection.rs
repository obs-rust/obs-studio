//! `remove_connection()` (`libobs/obs-encoder-remove-connection.c.h`,
//! #6296): the disconnect both stop paths end with. `obs_encoder_stop()`
//! runs it with `shutdown` true when the encoder's last callback goes, and
//! `full_stop()` with `shutdown` false on an encode error.
//!
//! An audio encoder is disconnected from its mix
//! (`audio_output_disconnect()` with `receive_audio`); any other type
//! ([`crate::encoder_bind::not_audio`]) stops its GPU encode when
//! `gpu_encode_available()`, else its raw video (`stop_raw_video()` with
//! `receive_video`). A grouped encoder then, under the group mutex, counts
//! one started encoder less ([`crate::encoder_lifecycle::started_dec`]);
//! once none is started ([`crate::encoder_lifecycle::group_idle`]) the
//! group's start timestamp goes back to 0, its frame rate divisor LCM to 1
//! and its reconfigure state is reset
//! ([`crate::encoder_group_reconfig::reset`]). Then the encoder is shut
//! down when `shutdown` is true (`obs_encoder_shutdown()` takes the init
//! mutex, so an encode error does not, to avoid a lock order inversion with
//! the outputs), marked not initialized and inactive.
//!
//! Every read and write goes through [`Encoder`], in the original's order,
//! so the private layout, the media calls, the group mutex and the shutdown
//! stay in C.

use crate::encoder_group_reconfig::Group;

/// One encoder being disconnected, as `remove_connection()` sees it.
pub trait Encoder {
    /// `encoder->info.type`.
    fn encoder_type(&mut self) -> i32;
    /// `audio_output_disconnect(encoder->media, encoder->mixer_idx,
    /// receive_audio, encoder)`.
    fn disconnect_audio(&mut self);
    /// `gpu_encode_available(encoder)`.
    fn gpu_encode_available(&mut self) -> bool;
    /// `stop_gpu_encode(encoder)`.
    fn stop_gpu_encode(&mut self);
    /// `stop_raw_video(encoder->media, receive_video, encoder)`.
    fn stop_raw_video(&mut self);
    /// `encoder->encoder_group`, kept for the group steps below; true when
    /// it is not NULL.
    fn load_group(&mut self) -> bool;
    /// `pthread_mutex_lock(&group->mutex)` on the loaded group.
    fn lock_group(&mut self);
    /// `group->num_encoders_started`.
    fn group_started(&mut self) -> u32;
    /// `group->num_encoders_started = started`.
    fn set_group_started(&mut self, started: u32);
    /// `group->start_timestamp = 0`.
    fn clear_start_timestamp(&mut self);
    /// `group->frame_rate_divisors_lcm = 1`.
    fn reset_divisors_lcm(&mut self);
    /// `group_reconfig_get(group)`.
    fn group_reconfig(&mut self) -> Group;
    /// `group_reconfig_set(group, &reconfig)`.
    fn set_group_reconfig(&mut self, reconfig: &Group);
    /// `pthread_mutex_unlock(&group->mutex)` on the loaded group.
    fn unlock_group(&mut self);
    /// `obs_encoder_shutdown(encoder)`.
    fn shutdown(&mut self);
    /// `encoder->initialized = false`.
    fn clear_initialized(&mut self);
    /// `os_atomic_set_bool(&encoder->active, false)`.
    fn set_inactive(&mut self);
}

/// `remove_connection(encoder, shutdown)`.
pub fn remove_connection<E: Encoder>(encoder: &mut E, shutdown: bool) {
    if !crate::encoder_bind::not_audio(encoder.encoder_type()) {
        encoder.disconnect_audio();
    } else if encoder.gpu_encode_available() {
        encoder.stop_gpu_encode();
    } else {
        encoder.stop_raw_video();
    }

    if encoder.load_group() {
        encoder.lock_group();
        let started = crate::encoder_lifecycle::started_dec(encoder.group_started());
        encoder.set_group_started(started);
        if crate::encoder_lifecycle::group_idle(started) {
            encoder.clear_start_timestamp();
            encoder.reset_divisors_lcm();

            let mut reconfig = encoder.group_reconfig();
            crate::encoder_group_reconfig::reset(&mut reconfig);
            encoder.set_group_reconfig(&reconfig);
        }
        encoder.unlock_group();
    }

    // obs_encoder_shutdown() takes the init mutex, so an encode error does
    // not shut down: an output ending capture takes the init mutex and the
    // video callback mutex in the other order (the original's comment).
    if shutdown {
        encoder.shutdown();
    }
    encoder.clear_initialized();

    encoder.set_inactive();
}
