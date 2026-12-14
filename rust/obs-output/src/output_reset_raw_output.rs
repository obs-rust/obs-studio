//! `reset_raw_output()` (`libobs/obs-output-reset-raw-output.c.h`, #6774):
//! what `obs_output_begin_data_capture_internal()` resets on a raw output's
//! first start (not on a reconnect).
//!
//! - The raw audio buffers are emptied first, always.
//! - With an audio mix (`output->audio`): the mix's rate, format and
//!   speakers, each replaced by a set conversion field
//!   (`audio_conversion_set`) through the fill rule an encoder's audio gets
//!   ([`crate::encoder_size::audio_defaults`]); then `sample_rate`,
//!   `planes` (`get_audio_planes()`), `total_audio_frames = 0` and
//!   `audio_size` (`get_audio_size(.., 1)`) from the result.
//! - Then `audio_start_ts` and `video_start_ts` are zeroed and the pause
//!   state is reset (`pause_reset()`).
//!
//! Each step goes through [`ResetRawOutputFields`] once, in the C's order.
//! Nothing comes from outside OBS: the conversion comes from the plugin
//! (`obs_output_set_audio_conversion()`), the mix from the core.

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

use crate::encoder_size::{AudioFill, audio_defaults};

/// The steps of `reset_raw_output()` on one output, each call one step.
pub trait ResetRawOutputFields {
    /// `clear_raw_audio_buffers(output)`.
    fn clear_raw_audio_buffers(&mut self);
    /// `output->audio != NULL`.
    fn has_audio(&mut self) -> bool;
    /// The mix's `samples_per_sec`, `format` and `speakers`
    /// (`audio_output_get_info(output->audio)`).
    fn mix_info(&mut self) -> AudioFill;
    /// `output->audio_conversion_set`.
    fn conversion_set(&mut self) -> bool;
    /// `output->audio_conversion`'s `samples_per_sec`, `format` and
    /// `speakers`.
    fn conversion(&mut self) -> AudioFill;
    /// `get_audio_planes(info.format, info.speakers)`.
    fn audio_planes(&mut self, info: AudioFill) -> usize;
    /// `get_audio_size(info.format, info.speakers, 1)`.
    fn audio_frame_size(&mut self, info: AudioFill) -> usize;
    /// `output->sample_rate = info.samples_per_sec`.
    fn set_sample_rate(&mut self, samples_per_sec: u32);
    /// `output->planes = planes`.
    fn set_planes(&mut self, planes: usize);
    /// `output->total_audio_frames = 0`.
    fn clear_total_audio_frames(&mut self);
    /// `output->audio_size = audio_size`.
    fn set_audio_size(&mut self, audio_size: usize);
    /// `output->audio_start_ts = 0; output->video_start_ts = 0`.
    fn clear_start_timestamps(&mut self);
    /// `pause_reset(&output->pause)`.
    fn pause_reset(&mut self);
}

/// `reset_raw_output(output)`.
pub fn reset_raw_output<F: ResetRawOutputFields + ?Sized>(output: &mut F) {
    output.clear_raw_audio_buffers();

    if output.has_audio() {
        let mix = output.mix_info();
        let info = if output.conversion_set() {
            audio_defaults(output.conversion(), mix)
        } else {
            mix
        };

        output.set_sample_rate(info.samples_per_sec);
        let planes = output.audio_planes(info);
        output.set_planes(planes);
        output.clear_total_audio_frames();
        let audio_size = output.audio_frame_size(info);
        output.set_audio_size(audio_size);
    }

    output.clear_start_timestamps();
    output.pause_reset();
}
