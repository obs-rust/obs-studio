//! `start_audio_encoders()`, `start_video_encoders()`,
//! `stop_audio_encoders()` and `stop_video_encoders()`
//! (`libobs/obs-output-start-stop-encoders.c.h`, #6821): an encoded
//! output's encoder starts and stops. `hook_data_capture()` calls the two
//! starts for an encoded output with audio or video, and
//! `end_data_capture_thread()` calls the two stops with the callback the
//! start used.
//!
//! - Start: for each slot below [`MAX_OUTPUT_AUDIO_ENCODERS`] (or
//!   [`MAX_OUTPUT_VIDEO_ENCODERS`]) that holds an encoder, in index order,
//!   `obs_encoder_start(encoder, encoded_callback, output)`. Empty slots
//!   are skipped.
//! - Stop: the same slots in the same order, `obs_encoder_stop(encoder,
//!   encoded_callback, output)`.
//!
//! The callback is opaque here and passed through unchanged
//! (`interleave_packets`, `default_encoded_callback` or `process_delay`),
//! so each stop names the callback its start did. Each slot test and each
//! start or stop goes through [`StartStopEncodersFields`] once, in the C's
//! order. Nothing comes from outside OBS: the slots are filled by the
//! frontend and plugins through the public encoder setters.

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

pub use crate::output_slots::{MAX_OUTPUT_AUDIO_ENCODERS, MAX_OUTPUT_VIDEO_ENCODERS};

/// Which of the output's encoder arrays a slot is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Track {
    /// `output->audio_encoders`.
    Audio,
    /// `output->video_encoders`.
    Video,
}

impl Track {
    /// The array's length.
    #[must_use]
    pub const fn slots(self) -> usize {
        match self {
            Self::Audio => MAX_OUTPUT_AUDIO_ENCODERS,
            Self::Video => MAX_OUTPUT_VIDEO_ENCODERS,
        }
    }
}

/// The steps of the four functions on one output, each call one step.
pub trait StartStopEncodersFields {
    /// `encoded_callback_t`, passed through unchanged.
    type Callback: Copy;
    /// The slot holds an encoder (`output->audio_encoders[idx]` or
    /// `output->video_encoders[idx]` is not NULL). `idx` is below
    /// [`Track::slots`].
    fn has_encoder(&mut self, track: Track, idx: usize) -> bool;
    /// `obs_encoder_start(<slot>, encoded_callback, output)`.
    fn start(&mut self, track: Track, idx: usize, encoded_callback: Self::Callback);
    /// `obs_encoder_stop(<slot>, encoded_callback, output)`.
    fn stop(&mut self, track: Track, idx: usize, encoded_callback: Self::Callback);
}

/// `start_audio_encoders(output, encoded_callback)`.
pub fn start_audio_encoders<F: StartStopEncodersFields + ?Sized>(
    output: &mut F,
    encoded_callback: F::Callback,
) {
    each(output, Track::Audio, encoded_callback, true);
}

/// `start_video_encoders(output, encoded_callback)`.
pub fn start_video_encoders<F: StartStopEncodersFields + ?Sized>(
    output: &mut F,
    encoded_callback: F::Callback,
) {
    each(output, Track::Video, encoded_callback, true);
}

/// `stop_audio_encoders(output, encoded_callback)`.
pub fn stop_audio_encoders<F: StartStopEncodersFields + ?Sized>(
    output: &mut F,
    encoded_callback: F::Callback,
) {
    each(output, Track::Audio, encoded_callback, false);
}

/// `stop_video_encoders(output, encoded_callback)`.
pub fn stop_video_encoders<F: StartStopEncodersFields + ?Sized>(
    output: &mut F,
    encoded_callback: F::Callback,
) {
    each(output, Track::Video, encoded_callback, false);
}

/// The loop all four share: each filled slot in index order.
fn each<F: StartStopEncodersFields + ?Sized>(
    output: &mut F,
    track: Track,
    encoded_callback: F::Callback,
    start: bool,
) {
    for idx in 0..track.slots() {
        if output.has_encoder(track, idx) {
            if start {
                output.start(track, idx, encoded_callback);
            } else {
                output.stop(track, idx, encoded_callback);
            }
        }
    }
}
