//! `start_raw_audio()` and `stop_raw_audio()`
//! (`libobs/obs-output-start-stop-raw-audio.c.h`, #6812): a raw output's
//! audio mix connections. `hook_data_capture()` calls `start_raw_audio()`
//! for a raw output with audio, and `end_data_capture_thread()` calls
//! `stop_raw_audio()` for the same output.
//!
//! - With `raw_audio2`: for each mix below `MAX_AUDIO_MIXES` whose bit is
//!   set in the mixer mask ([`mix_on`]), connect (or disconnect)
//!   `default_raw_audio_callback()` on that mix. The mask is read again for
//!   each mix, as the C reads `output->mixer_mask` in the loop.
//! - Else with `raw_audio`: the same on the first mixer only
//!   ([`first_mixer`] of the mask).
//! - Then, with `raw_audio_monitoring` and a monitoring mix in the core:
//!   connect (or disconnect) `raw_audio_monitoring_callback()` on it.
//!
//! Each test and each connection goes through [`StartStopRawAudioFields`]
//! once, in the C's order; `raw_audio` is asked only without `raw_audio2`,
//! and the monitoring mix only with `raw_audio_monitoring`. Nothing comes
//! from outside OBS: the callbacks are the output plugin's, the mask the
//! frontend's.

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

pub use crate::raw_audio::mix_on;
pub use crate::video_checks::{MAX_AUDIO_MIXES, first_mixer};

/// The steps of `start_raw_audio()` and `stop_raw_audio()` on one output,
/// each call one step.
pub trait StartStopRawAudioFields {
    /// `output->info.raw_audio2 != NULL`.
    fn has_raw_audio2(&mut self) -> bool;
    /// `output->info.raw_audio != NULL`.
    fn has_raw_audio(&mut self) -> bool;
    /// Read `output->mixer_mask`.
    fn mixer_mask(&mut self) -> usize;
    /// `audio_output_connect(output->audio, mix_idx,
    /// get_audio_conversion(output), default_raw_audio_callback, output)`.
    fn connect(&mut self, mix_idx: usize);
    /// `audio_output_disconnect(output->audio, mix_idx,
    /// default_raw_audio_callback, output)`.
    fn disconnect(&mut self, mix_idx: usize);
    /// `output->info.raw_audio_monitoring != NULL`.
    fn has_raw_audio_monitoring(&mut self) -> bool;
    /// `obs->audio.monitoring_mix != NULL`.
    fn has_monitoring_mix(&mut self) -> bool;
    /// `monitoring_mix_output_connect(obs->audio.monitoring_mix,
    /// raw_audio_monitoring_callback, output)`.
    fn monitoring_connect(&mut self);
    /// `monitoring_mix_output_disconnect(obs->audio.monitoring_mix,
    /// raw_audio_monitoring_callback, output)`.
    fn monitoring_disconnect(&mut self);
}

/// `start_raw_audio(output)`.
#[allow(clippy::todo)]
pub fn start_raw_audio<F: StartStopRawAudioFields + ?Sized>(_output: &mut F) {
    todo!("#6812")
}

/// `stop_raw_audio(output)`.
#[allow(clippy::todo)]
pub fn stop_raw_audio<F: StartStopRawAudioFields + ?Sized>(_output: &mut F) {
    todo!("#6812")
}
