//! `raw_audio_monitoring_callback()`
//! (`libobs/obs-output-raw-audio-monitoring-callback.c.h`, #6792): the audio
//! callback `start_raw_audio()` connects to the monitoring mix for a raw
//! output whose `info.raw_audio_monitoring` is set, called once for each
//! packet of that mix.
//!
//! - A NULL packet returns at once.
//! - So does an empty one (`frames == 0`).
//! - So does any packet while data capture is not active (`data_active()`).
//! - Otherwise the plugin's `raw_audio_monitoring` gets the output's data and
//!   the packet, unchanged.
//!
//! Each step goes through [`RawAudioMonitoringCallbackFields`] once, in the
//! C's order: the NULL check, the frame count, the active check, then the
//! plugin call. Nothing comes from outside OBS: the packet comes from the
//! monitoring mix and the output from libobs.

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

/// The steps of `raw_audio_monitoring_callback()` on one output and one
/// packet, each call one step.
pub trait RawAudioMonitoringCallbackFields {
    /// `in != NULL`.
    fn has_packet(&mut self) -> bool;
    /// Read `in->frames` (only for a packet that is not NULL).
    fn frames(&mut self) -> u32;
    /// `data_active(output)`.
    fn data_active(&mut self) -> bool;
    /// `output->info.raw_audio_monitoring(output->context.data, in)`.
    fn raw_audio_monitoring(&mut self);
}

/// `raw_audio_monitoring_callback(output, in)`.
pub fn raw_audio_monitoring_callback<F: RawAudioMonitoringCallbackFields + ?Sized>(output: &mut F) {
    if !output.has_packet() || output.frames() == 0 || !output.data_active() {
        return;
    }

    output.raw_audio_monitoring();
}
