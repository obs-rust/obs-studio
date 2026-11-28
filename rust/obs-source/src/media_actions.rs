//! Safe core of `libobs/obs-source-media-actions.c.h`:
//! `process_media_actions()` (no `EXPORT`), the drain of a source's media
//! action queue that `obs_source_video_tick()` runs once per tick for a
//! source with `OBS_SOURCE_CONTROLLABLE_MEDIA`. The `obs_source_media_*()`
//! control calls ([`crate::media_controls`]) fill the queue.
//!
//! Until the queue is empty: take the front action off it under
//! `media_actions_mutex` (released before anything else runs, so a callback
//! or a signal handler may queue more, which run in the same tick), ask
//! [`crate::media_admission`] what it does, call the source's matching
//! `info.media_*` callback, then emit the signal it names on the source's
//! own handler. A `MEDIA_ACTION_NONE` (also what an empty queue gives) ends
//! the tick; a type outside the enum calls and signals nothing. The queue,
//! its mutex, the callbacks and the signal stay C, reached through
//! [`Source`].
//!
//! No intentional differences from C.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::unreachable
)]

use crate::media_admission::{self, Dispatch, action};
use core::ffi::CStr;

/// A `struct media_action` taken off the queue: its type, and the union
/// member that type uses (`pause` for a play/pause, `ms` for a set-time;
/// false and 0 otherwise, never read).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Action {
    /// Its `enum media_action_type` value, as int.
    pub action_type: i32,
    /// `action.pause`, for `MEDIA_ACTION_PLAY_PAUSE`.
    pub pause: bool,
    /// `action.ms`, for `MEDIA_ACTION_SET_TIME`.
    pub ms: i64,
}

impl Action {
    /// What the C's loop holds when the queue was empty:
    /// `MEDIA_ACTION_NONE`.
    pub const NONE: Self = Self {
        action_type: action::NONE,
        pause: false,
        ms: 0,
    };
}

/// The queue, the callbacks and the signal of one live source, each method
/// one C step.
pub trait Source {
    /// Under `media_actions_mutex`: copies and pops the front action, `None`
    /// when the queue is empty. The mutex is released on return.
    fn pop(&mut self) -> Option<Action>;
    /// `info.media_play_pause(context.data, pause)`.
    fn play_pause(&mut self, pause: bool);
    /// `info.media_restart(context.data)`.
    fn restart(&mut self);
    /// `info.media_stop(context.data)`.
    fn stop(&mut self);
    /// `info.media_next(context.data)`.
    fn next(&mut self);
    /// `info.media_previous(context.data)`.
    fn previous(&mut self);
    /// `info.media_set_time(context.data, ms)`.
    fn set_time(&mut self, ms: i64);
    /// `obs_source_dosignal(source, NULL, signal)`: the source's own
    /// handler, with only the source.
    fn signal(&mut self, signal: &'static CStr);
}

/// `process_media_actions(source)`.
pub fn process<S: Source>(source: &mut S) {
    loop {
        let action = source.pop().unwrap_or(Action::NONE);
        let dispatch = media_admission::dispatch(action.action_type);
        match dispatch {
            Dispatch::Return => return,
            Dispatch::PlayPause => source.play_pause(action.pause),
            Dispatch::Restart => source.restart(),
            Dispatch::Stop => source.stop(),
            Dispatch::Next => source.next(),
            Dispatch::Previous => source.previous(),
            Dispatch::SetTime => source.set_time(action.ms),
            Dispatch::Skip => {}
        }
        let pause = media_admission::signal_reads_pause(Some(dispatch)) && action.pause;
        if let Some(signal) = media_admission::signal(Some(dispatch), pause) {
            source.signal(signal);
        }
    }
}
