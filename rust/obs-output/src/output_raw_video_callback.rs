//! `default_raw_video_callback()` (`libobs/obs-output-raw-video-callback.c.h`,
//! #6734): the video callback a raw (unencoded) output gets from
//! `video_output_connect2()` in `hook_data_capture()`, called once for each
//! frame of the mix.
//!
//! - A frame the pause check (`video_pause_check()` on the output's pause
//!   record and the frame's timestamp, #6670) swallows returns at once: no
//!   `raw_video` call and no `total_frames` increment.
//! - Otherwise, while data capture is active (`data_active()`), the plugin's
//!   `raw_video` gets the output's data and the frame, between
//!   `obs_output_profiler_begin()` and `obs_output_profiler_end()` with the
//!   start the begin returned.
//! - `total_frames` is incremented for every frame the pause check let
//!   through, whether or not data capture was active.
//!
//! Each step goes through [`RawVideoCallbackFields`] once, in the C's order:
//! the frame's timestamp, the pause check, the active check, then the
//! profiler begin, the plugin call and the profiler end, then the count.
//! Nothing comes from outside OBS: the frame comes from the video mix and
//! the output from libobs.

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

/// The steps of `default_raw_video_callback()` on one output and one frame,
/// each call one step.
pub trait RawVideoCallbackFields {
    /// Read `frame->timestamp`.
    fn frame_timestamp(&mut self) -> u64;
    /// `video_pause_check(&output->pause, timestamp)`: true swallows the
    /// frame.
    fn pause_check(&mut self, timestamp: u64) -> bool;
    /// `data_active(output)`.
    fn data_active(&mut self) -> bool;
    /// `obs_output_profiler_begin()`.
    fn profiler_begin(&mut self) -> u64;
    /// `output->info.raw_video(output->context.data, frame)`.
    fn raw_video(&mut self);
    /// `obs_output_profiler_end(&output->profiler, start)`.
    fn profiler_end(&mut self, start: u64);
    /// `os_atomic_inc_long(&output->total_frames)`.
    fn count_frame(&mut self);
}

/// `default_raw_video_callback(output, frame)`.
pub fn raw_video_callback<F: RawVideoCallbackFields + ?Sized>(output: &mut F) {
    let timestamp = output.frame_timestamp();
    if output.pause_check(timestamp) {
        return;
    }

    if output.data_active() {
        let profiler_start = output.profiler_begin();
        output.raw_video();
        output.profiler_end(profiler_start);
    }
    output.count_frame();
}
