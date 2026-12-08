//! `add_connection()` (`libobs/obs-encoder-add-connection.c.h`, #6307): the
//! connect `obs_encoder_start()` runs when an encoder's first callback is
//! added, the counterpart of [`crate::encoder_remove_connection`].
//!
//! An audio encoder gets its audio conversion info (`get_audio_info()`) and
//! is connected to its mix (`audio_output_connect()` with `receive_audio`).
//! Any other type ([`crate::encoder_bind::not_audio`]) gets its video scale
//! info (`get_video_info()`, which may call the plugin) first, then starts
//! its GPU encode when `gpu_encode_available()`, else its raw video
//! (`start_raw_video()` with that info, its frame rate divisor and
//! `receive_video`). A grouped encoder then, under the group mutex, sets an
//! unset frame rate divisor LCM ([`crate::encoder_lifecycle::lcm_unset`]) to
//! 1, takes the LCM of it and the encoder's divisor
//! ([`crate::encoder_group_reconfig::lcm`]), counts one more started
//! encoder ([`crate::encoder_lifecycle::started_inc`]) and asks whether
//! every encoder of the group is now started
//! ([`crate::encoder_lifecycle::group_ready`]); after the unlock a ready
//! group goes on the core's ready list (`add_ready_encoder_group()`). Then
//! the encoder is marked active.
//!
//! Every read and write goes through [`Encoder`], in the original's order,
//! so the private layout, the media calls, the info structs and the group
//! mutex stay in C.

/// One encoder being connected, as `add_connection()` sees it.
pub trait Encoder {
    /// `encoder->info.type`.
    fn encoder_type(&mut self) -> i32;
    /// `get_audio_info(encoder, &audio_info)` on a zeroed info, then
    /// `audio_output_connect(encoder->media, encoder->mixer_idx,
    /// &audio_info, receive_audio, encoder)`.
    fn connect_audio(&mut self);
    /// `get_video_info(encoder, &info)` on a zeroed info, kept for
    /// [`Encoder::start_raw_video`].
    fn video_info(&mut self);
    /// `gpu_encode_available(encoder)`.
    fn gpu_encode_available(&mut self) -> bool;
    /// `start_gpu_encode(encoder)`.
    fn start_gpu_encode(&mut self);
    /// `start_raw_video(encoder->media, &info, encoder->frame_rate_divisor,
    /// receive_video, encoder)` with the info [`Encoder::video_info`] kept.
    fn start_raw_video(&mut self);
    /// `encoder->encoder_group`, kept for the group steps below; true when
    /// it is not NULL.
    fn load_group(&mut self) -> bool;
    /// `pthread_mutex_lock(&group->mutex)` on the loaded group.
    fn lock_group(&mut self);
    /// `group->frame_rate_divisors_lcm`.
    fn divisors_lcm(&mut self) -> u32;
    /// `group->frame_rate_divisors_lcm = lcm`.
    fn set_divisors_lcm(&mut self, lcm: u32);
    /// `encoder->frame_rate_divisor`.
    fn frame_rate_divisor(&mut self) -> u32;
    /// `group->num_encoders_started`.
    fn group_started(&mut self) -> u32;
    /// `group->num_encoders_started = started`.
    fn set_group_started(&mut self, started: u32);
    /// `group->encoders.num`.
    fn group_encoders(&mut self) -> usize;
    /// `pthread_mutex_unlock(&group->mutex)` on the loaded group.
    fn unlock_group(&mut self);
    /// `add_ready_encoder_group(encoder)`.
    fn add_ready_group(&mut self);
    /// `os_atomic_set_bool(&encoder->active, true)`.
    fn set_active(&mut self);
}

/// `add_connection(encoder)`.
pub fn add_connection<E: Encoder>(encoder: &mut E) {
    if !crate::encoder_bind::not_audio(encoder.encoder_type()) {
        encoder.connect_audio();
    } else {
        encoder.video_info();
        if encoder.gpu_encode_available() {
            encoder.start_gpu_encode();
        } else {
            encoder.start_raw_video();
        }
    }

    if encoder.load_group() {
        encoder.lock_group();
        if crate::encoder_lifecycle::lcm_unset(encoder.divisors_lcm()) {
            encoder.set_divisors_lcm(1);
        }

        // The LCM of every divisor is the alignment boundary for a group
        // reconfigure: a DBR bitrate change makes every encoder of the group
        // reconfigure on the same frame, the next PTS where all of them have
        // a frame (the original's comment, shortened).
        let lcm = encoder.divisors_lcm();
        let divisor = encoder.frame_rate_divisor();
        encoder.set_divisors_lcm(crate::encoder_group_reconfig::lcm(lcm, divisor));

        let started = crate::encoder_lifecycle::started_inc(encoder.group_started());
        encoder.set_group_started(started);
        let ready = crate::encoder_lifecycle::group_ready(started, encoder.group_encoders());
        encoder.unlock_group();
        if ready {
            encoder.add_ready_group();
        }
    }

    encoder.set_active();
}
