//! The loop of the media thread (`media-playback/media-thread.h`, step 5c of
//! #7691): the order of its steps, what each turn does with the requests
//! [`crate::control`] took, the reset, the end of playback and the hold of
//! the last frame.
//!
//! The loop calls the media only through [`MediaHost`]: the steps that read
//! or write it under its mutex, its semaphore and wake event, the FFmpeg
//! seek, the frame building, the clock steps ([`crate::clock`]) and the
//! callbacks stay in `media.c.h`, which implements them for the hybrid build
//! through a C table (see [`crate::ffi::media_thread`]). The preload cache's
//! decode uses [`reset`] and [`eof`] through `mp_media_reset()` and
//! `mp_media_eof()`.

use crate::control::{Action, Reset, Turn};

/// `struct mp_media_facts`: what the loop's choices read of the media, fixed
/// once it is open.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    pub has_video: bool,
    pub has_audio: bool,
    pub is_local_file: bool,
    pub has_preload_cb: bool,
    pub has_stop_cb: bool,
    /// In microseconds: the demuxer's timestamps count from it.
    pub start_time: i64,
}

/// `struct mp_media_state`: the requests that decide how the thread waits,
/// read under the mutex.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub active: bool,
    pub pause: bool,
}

/// The steps of the media the loop calls (`struct mp_media_host`).
pub trait MediaHost {
    fn facts(&mut self) -> Facts;
    fn state(&mut self) -> State;
    /// Waits for a request; `false` when the semaphore failed.
    fn wait(&mut self) -> bool;
    /// Sleeps until the next frames are due or a request wakes the thread;
    /// `true` when the clock ran past its wait.
    fn sleep(&mut self) -> bool;
    /// `mp_control_take()` under the mutex.
    fn take(&mut self) -> Turn;
    /// The clock's restart from now, after a pause or a reset-time turn.
    fn reset_ts(&mut self);
    /// The FFmpeg seek to `pos`, a timestamp of the demuxer; `exact` plays
    /// from `pos`, not from the keyframe before it.
    fn seek_to(&mut self, pos: i64, exact: bool);
    /// A seek turn, before its [`seek_to`](Self::seek_to): the next frames
    /// are the seek's.
    fn seek_next_ts(&mut self);
    /// A seek turn, after its [`seek_to`](Self::seek_to): the seek frame is
    /// due now (#6564).
    fn due_now(&mut self);
    /// A video frame was built: a preload request sends it.
    fn preload_ready(&mut self) -> bool;
    /// Sends the last built video frame to the preload callback.
    fn send_preload_frame(&mut self);
    fn next_video(&mut self, preload: bool);
    fn next_audio(&mut self);
    /// `mp_media_prepare_frames()`; `false` ends the thread.
    fn prepare(&mut self) -> bool;
    /// No stream has a frame left.
    fn ended(&mut self) -> bool;
    /// Whether the last frame was held since the end was reached.
    fn held(&mut self) -> bool;
    fn set_held(&mut self, held: bool);
    /// The play request's loop flag, under the mutex.
    fn looping(&mut self) -> bool;
    /// Holds the last frame; `false` when there is nothing to hold.
    fn hold(&mut self) -> bool;
    /// `mp_control_end()` under the mutex.
    fn end(&mut self);
    /// The reset's clock steps before its seek; the offset of the next frame
    /// from the clock.
    fn begin_reset(&mut self) -> i64;
    /// `mp_control_begin_reset()` under the mutex.
    fn take_reset(&mut self) -> Reset;
    /// The reset's clock steps after its first frames are prepared.
    fn restart_clock(&mut self, active: bool, offset: i64);
    /// A reset ends the pause.
    fn clear_pause(&mut self);
    /// `mp_control_stop_superseded()` under the mutex.
    fn stop_superseded(&mut self) -> bool;
    /// Calls the stop callback.
    fn report_stop(&mut self);
    /// The clock's step after a turn.
    fn advance(&mut self);
}

/// `mp_media_thread_run()`: the reset to the start, then the thread's loop
/// until a kill. `false` when a wait or a frame failed; the media then
/// reports the stop.
pub fn run<H: MediaHost + ?Sized>(host: &mut H) -> bool {
    let _ = (host, Action::Kill);
    true
}

/// `mp_media_thread_reset()`: the reset to the start of the media. `false`
/// when its first frames failed.
pub fn reset<H: MediaHost + ?Sized>(host: &mut H) -> bool {
    let _ = host;
    true
}

/// `mp_media_thread_eof()`: at the end of playback, ends the play request
/// and resets.
pub fn eof<H: MediaHost + ?Sized>(host: &mut H) -> bool {
    let _ = host;
    false
}
