//! `end_data_capture_thread()`, `shutdown_unstarted_encoders()` and
//! `shutdown_unstarted_encoders_thread()`
//! (`libobs/obs-output-end-data-capture-threads.c.h`, #6862): the two bodies
//! `obs_output_end_data_capture_internal()` runs on the output's end-capture
//! thread (or inline, when the thread cannot be created).
//!
//! - `end_data_capture_thread()`: an encoded output ([`encoded`]) picks the
//!   callback its capture started with: `process_delay` while a delay runs
//!   ([`delay_on`]), else `interleave_packets` for an output with video and
//!   audio ([`interleave`]), else `default_encoded_callback`; then stops the
//!   video encoders, then the audio encoders, with it. Any other output
//!   stops the raw video (with `default_raw_video_callback`), then the raw
//!   audio. Each only with its flag ([`has_video`], [`has_audio`]). Then the
//!   service is deactivated (with [`service`]), the delay cleaned up (while
//!   one runs), `active` cleared, "deactivate" sent, `stopping_event`
//!   signalled and `end_data_capture_thread_active` cleared, in that order.
//! - `shutdown_unstarted_encoders()`: `obs_encoder_shutdown_unstarted()` on
//!   each video slot that holds an encoder, in index order, then each audio
//!   slot.
//! - `shutdown_unstarted_encoders_thread()`: that, then
//!   `end_data_capture_thread_active` cleared.
//!
//! Intentional difference from the C (#7927): after "deactivate", the thread
//! sends the "stop" of a stop that waits for the capture to end. The C left it
//! out when the plugin's stop answered nothing.
//!
//! Each step goes through [`EndCaptureThreadsFields`] once, in the C's
//! order. The callbacks are opaque here: the adapter hands back the
//! addresses the capture connected, and they pass through unchanged, so each
//! disconnect names the callback its connect did. Nothing comes from outside
//! OBS: the flags are the plugin's, the delay the frontend's.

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

pub use crate::output_start_stop_encoders::Track;
use crate::output_stop::{delay_on, encoded, has_audio, has_video, service};
use crate::raw_audio::interleave;

/// The steps of the three functions on one output, each call one step.
pub trait EndCaptureThreadsFields {
    /// `encoded_callback_t`, passed through unchanged.
    type EncodedCallback: Copy;
    /// The raw video callback, passed through unchanged.
    type RawVideoCallback: Copy;
    /// Read `output->info.flags`.
    fn flags(&mut self) -> u32;
    /// Read `output->active_delay_ns`.
    fn active_delay_ns(&mut self) -> u64;
    /// The address of `process_delay`.
    fn process_delay(&mut self) -> Self::EncodedCallback;
    /// The address of `interleave_packets`.
    fn interleave_packets(&mut self) -> Self::EncodedCallback;
    /// The address of `default_encoded_callback`, the one the capture
    /// connected.
    fn default_encoded_callback(&mut self) -> Self::EncodedCallback;
    /// `stop_video_encoders(output, encoded_callback)`.
    fn stop_video_encoders(&mut self, encoded_callback: Self::EncodedCallback);
    /// `stop_audio_encoders(output, encoded_callback)`.
    fn stop_audio_encoders(&mut self, encoded_callback: Self::EncodedCallback);
    /// The address of `default_raw_video_callback`, the one the capture
    /// connected.
    fn default_raw_video_callback(&mut self) -> Self::RawVideoCallback;
    /// `stop_raw_video(output->video, callback, output)`.
    fn stop_raw_video(&mut self, callback: Self::RawVideoCallback);
    /// `stop_raw_audio(output)`.
    fn stop_raw_audio(&mut self);
    /// `obs_service_deactivate(output->service, false)`.
    fn deactivate_service(&mut self);
    /// `obs_output_cleanup_delay(output)`.
    fn cleanup_delay(&mut self);
    /// `os_atomic_set_bool(&output->active, false)`.
    fn clear_active(&mut self);
    /// `do_output_signal(output, "deactivate")`.
    fn signal_deactivate(&mut self);
    /// No C counterpart: finishes a stop that waits for this end (#7927).
    fn finish_owed_stop(&mut self);
    /// `os_event_signal(output->stopping_event)`.
    fn signal_stopping(&mut self);
    /// `os_atomic_set_bool(&output->end_data_capture_thread_active, false)`.
    fn clear_end_thread_active(&mut self);
    /// The slot holds an encoder. `idx` is below [`Track::slots`].
    fn has_encoder(&mut self, track: Track, idx: usize) -> bool;
    /// `obs_encoder_shutdown_unstarted(<slot>)`.
    fn shutdown_unstarted(&mut self, track: Track, idx: usize);
}

/// `end_data_capture_thread(output)`.
pub fn end_data_capture_thread<F: EndCaptureThreadsFields + ?Sized>(output: &mut F) {
    let flags = output.flags();
    let video = has_video(flags);
    let audio = has_audio(flags);

    if encoded(flags) {
        let encoded_callback = if delay_on(output.active_delay_ns()) {
            output.process_delay()
        } else if interleave(video, audio) {
            output.interleave_packets()
        } else {
            output.default_encoded_callback()
        };
        if video {
            output.stop_video_encoders(encoded_callback);
        }
        if audio {
            output.stop_audio_encoders(encoded_callback);
        }
    } else {
        if video {
            let callback = output.default_raw_video_callback();
            output.stop_raw_video(callback);
        }
        if audio {
            output.stop_raw_audio();
        }
    }

    if service(flags) {
        output.deactivate_service();
    }
    if delay_on(output.active_delay_ns()) {
        output.cleanup_delay();
    }

    // Signal consumers may run at once on another thread: `active` is
    // cleared before they wake.
    output.clear_active();
    output.signal_deactivate();
    output.finish_owed_stop();
    output.signal_stopping();
    output.clear_end_thread_active();
}

/// `shutdown_unstarted_encoders(output)`.
pub fn shutdown_unstarted_encoders<F: EndCaptureThreadsFields + ?Sized>(output: &mut F) {
    for track in [Track::Video, Track::Audio] {
        for idx in 0..track.slots() {
            if output.has_encoder(track, idx) {
                output.shutdown_unstarted(track, idx);
            }
        }
    }
}

/// `shutdown_unstarted_encoders_thread(output)`.
pub fn shutdown_unstarted_encoders_thread<F: EndCaptureThreadsFields + ?Sized>(output: &mut F) {
    shutdown_unstarted_encoders(output);
    output.clear_end_thread_active();
}
