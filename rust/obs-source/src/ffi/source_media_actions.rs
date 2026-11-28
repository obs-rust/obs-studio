//! C ABI for `libobs/obs-source-media-actions.c.h`: `process_media_actions()`,
//! declared in `obs-source.c.h` without `EXPORT` (`obs_source_video_tick()`
//! runs it), so the shim stays hidden (`rust-hidden.d`).
//!
//! Runs the safe core ([`crate::media_actions`]) over the adapters of
//! `obs-source-media-actions-fields.c.h`: the queue pop under
//! `media_actions_mutex` (the original step, reading only the union member
//! the type uses), the six `info.media_*` calls with `context.data`, and
//! `obs_source_dosignal(source, NULL, signal)`.
//!
//! No intentional differences from C. Like the C, nothing checks the source
//! or the callbacks: the tick checked the source, and the control calls
//! queued only actions whose callback was set.
use crate::media_actions::{self, Action, Source};
use core::ffi::{CStr, c_char, c_int, c_void};

unsafe extern "C" {
    fn obs_source_media_actions_pop(
        source: *mut c_void,
        action_type: *mut c_int,
        pause: *mut bool,
        ms: *mut i64,
    ) -> bool;
    fn obs_source_media_actions_play_pause(source: *mut c_void, pause: bool);
    fn obs_source_media_actions_restart(source: *mut c_void);
    fn obs_source_media_actions_stop(source: *mut c_void);
    fn obs_source_media_actions_next(source: *mut c_void);
    fn obs_source_media_actions_previous(source: *mut c_void);
    fn obs_source_media_actions_set_time(source: *mut c_void, ms: i64);
    fn obs_source_media_actions_signal(source: *mut c_void, signal: *const c_char);
}

/// A live source, its queue, callbacks and handler reached through the
/// adapters. No reference to a source field spans a call.
struct Live(*mut c_void);

impl Source for Live {
    fn pop(&mut self) -> Option<Action> {
        let mut action_type: c_int = 0;
        let mut pause = false;
        let mut ms = 0_i64;
        // SAFETY: a live source whose queue and mutex the adapter owns; the
        // outputs are locals.
        let popped =
            unsafe { obs_source_media_actions_pop(self.0, &mut action_type, &mut pause, &mut ms) };
        popped.then_some(Action {
            action_type,
            pause,
            ms,
        })
    }
    fn play_pause(&mut self, pause: bool) {
        // SAFETY: a live source; the callback was set when the action was
        // queued, as the C relies on.
        unsafe { obs_source_media_actions_play_pause(self.0, pause) }
    }
    fn restart(&mut self) {
        // SAFETY: as `play_pause`.
        unsafe { obs_source_media_actions_restart(self.0) }
    }
    fn stop(&mut self) {
        // SAFETY: as `play_pause`.
        unsafe { obs_source_media_actions_stop(self.0) }
    }
    fn next(&mut self) {
        // SAFETY: as `play_pause`.
        unsafe { obs_source_media_actions_next(self.0) }
    }
    fn previous(&mut self) {
        // SAFETY: as `play_pause`.
        unsafe { obs_source_media_actions_previous(self.0) }
    }
    fn set_time(&mut self, ms: i64) {
        // SAFETY: as `play_pause`.
        unsafe { obs_source_media_actions_set_time(self.0, ms) }
    }
    fn signal(&mut self, signal: &'static CStr) {
        // SAFETY: a live source and a static signal name; the dispatch is
        // synchronous.
        unsafe { obs_source_media_actions_signal(self.0, signal.as_ptr()) }
    }
}

/// `process_media_actions(source)`.
///
/// # Safety
/// `source` must be a live, non-null source for the call, including its
/// callbacks and synchronous signal handlers, under the original C
/// function's contract (the video thread's tick).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn process_media_actions(source: *mut c_void) {
    media_actions::process(&mut Live(source));
}
