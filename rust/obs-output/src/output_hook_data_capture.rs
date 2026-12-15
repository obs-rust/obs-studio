//! `hook_data_capture()` (`libobs/obs-output-hook-data-capture.c.h`,
//! #6917): the body `obs_output_begin_data_capture()` runs to connect the
//! capture.
//!
//! - An encoded output: the packet data is reset under
//!   `interleaved_mutex`; the callback is `interleave_packets` with video
//!   and audio ([`interleave`]), else `default_encoded_callback`. With a
//!   delay ([`delay_on`]), the delay fields are armed with that callback
//!   (`active_delay_ns` from [`delay_ns`], then `delay_cur_flags`,
//!   `delay_callback` and `delay_active`), the delay line is logged, and
//!   `process_delay` takes its place. Then the audio encoders start, then
//!   the video encoders, each only with its flag.
//! - A raw output: the raw video starts with `default_raw_video_callback`,
//!   then the raw audio, each only with its flag.
//!
//! Each step goes through [`HookDataCaptureFields`] once, in the C's order.
//! The callbacks are opaque here: the adapter hands back the addresses
//! `end_data_capture_thread()` later disconnects, and they pass through
//! unchanged. Nothing comes from outside OBS: the flags are the plugin's,
//! the delay the frontend's.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

pub use crate::output_stop::{encoded, has_audio, has_video};
pub use crate::raw_audio::{delay_ns, delay_on, interleave};

/// The steps of `hook_data_capture()` on one output, each call one step.
pub trait HookDataCaptureFields {
    /// `encoded_callback_t`, passed through unchanged.
    type EncodedCallback: Copy;
    /// The raw video callback, passed through unchanged.
    type RawVideoCallback: Copy;
    /// Read `output->info.flags`.
    fn flags(&mut self) -> u32;
    /// `pthread_mutex_lock(&output->interleaved_mutex)`.
    fn lock_interleaved(&mut self);
    /// `reset_packet_data(output)`.
    fn reset_packet_data(&mut self);
    /// `pthread_mutex_unlock(&output->interleaved_mutex)`.
    fn unlock_interleaved(&mut self);
    /// The address of `interleave_packets`.
    fn interleave_packets(&mut self) -> Self::EncodedCallback;
    /// The address of `default_encoded_callback`, the one
    /// `end_data_capture_thread()` disconnects.
    fn default_encoded_callback(&mut self) -> Self::EncodedCallback;
    /// The address of `process_delay`.
    fn process_delay(&mut self) -> Self::EncodedCallback;
    /// Read `output->delay_sec`.
    fn delay_sec(&mut self) -> u32;
    /// `active_delay_ns`, `delay_cur_flags = delay_flags`, `delay_callback`
    /// and then `delay_active = true`, in that order.
    fn arm_delay(&mut self, active_delay_ns: u64, delay_callback: Self::EncodedCallback);
    /// The "second delay active" log line, with `preserve_active()`.
    fn log_delay(&mut self, delay_sec: u32);
    /// `start_audio_encoders(output, encoded_callback)`.
    fn start_audio_encoders(&mut self, encoded_callback: Self::EncodedCallback);
    /// `start_video_encoders(output, encoded_callback)`.
    fn start_video_encoders(&mut self, encoded_callback: Self::EncodedCallback);
    /// The address of `default_raw_video_callback`, the one
    /// `end_data_capture_thread()` disconnects.
    fn default_raw_video_callback(&mut self) -> Self::RawVideoCallback;
    /// `start_raw_video(output->video,
    /// obs_output_get_video_conversion(output), 1, callback, output)`.
    fn start_raw_video(&mut self, callback: Self::RawVideoCallback);
    /// `start_raw_audio(output)`.
    fn start_raw_audio(&mut self);
}

/// `hook_data_capture(output)`.
pub fn hook_data_capture<F: HookDataCaptureFields + ?Sized>(output: &mut F) {
    let flags = output.flags();
    let video = has_video(flags);
    let audio = has_audio(flags);

    if encoded(flags) {
        output.lock_interleaved();
        output.reset_packet_data();
        output.unlock_interleaved();

        let mut encoded_callback = if interleave(video, audio) {
            output.interleave_packets()
        } else {
            output.default_encoded_callback()
        };

        let delay_sec = output.delay_sec();
        if delay_on(delay_sec) {
            output.arm_delay(delay_ns(delay_sec), encoded_callback);
            encoded_callback = output.process_delay();
            output.log_delay(delay_sec);
        }

        if audio {
            output.start_audio_encoders(encoded_callback);
        }
        if video {
            output.start_video_encoders(encoded_callback);
        }
    } else {
        if video {
            let callback = output.default_raw_video_callback();
            output.start_raw_video(callback);
        }
        if audio {
            output.start_raw_audio();
        }
    }
}
