//! The loop of the preload cache's thread (`media-playback/cache-thread.h`,
//! step 5b of #7691): the order of its steps, what each turn does with the
//! requests [`crate::control`] took, the restart, the end of playback and the
//! hold of the last frame.
//!
//! The loop calls the cache only through [`CacheHost`]: the steps that read
//! or write it under its mutex, its semaphore and wake event, the decode, the
//! cursor ([`crate::cursor`]) and the callbacks stay in `cache.c.h`, which
//! implements them for the hybrid build through a C table (see
//! [`crate::ffi::cache_thread`]).

use crate::control::{Action, Reset, Turn};

/// `struct mp_cache_facts`: what the loop's choices read of the cache, fixed
/// once the decode is done.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    pub has_video: bool,
    pub has_audio: bool,
    /// A frame was decoded: a preload request sends the first one.
    pub has_video_frames: bool,
    pub has_seek_cb: bool,
    pub has_preload_cb: bool,
    pub has_stop_cb: bool,
}

/// `struct mp_cache_state`: the requests that decide how the thread waits,
/// read under the mutex.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub active: bool,
    pub pause: bool,
}

/// The steps of the cache the loop calls (`struct mp_cache_host`).
pub trait CacheHost {
    /// Decodes the whole file into the cache; `false` ends the thread.
    fn decode(&mut self) -> bool;
    /// Read once, after the decode.
    fn facts(&mut self) -> Facts;
    fn state(&mut self) -> State;
    /// Waits for a request; `false` when the semaphore failed.
    fn wait(&mut self) -> bool;
    /// Sleeps until the next frame is due or a request wakes the thread;
    /// `true` when the clock ran past its wait.
    fn sleep(&mut self) -> bool;
    /// `mp_control_take()` under the mutex.
    fn take(&mut self) -> Turn;
    /// The clock's restart after a pause.
    fn reset_ts(&mut self);
    /// The seek of the cursor to `pos`.
    fn seek_to(&mut self, pos: i64);
    /// A seek turn, before its [`seek_to`](Self::seek_to): the next frames
    /// are the seek's.
    fn seek_next_ts(&mut self);
    /// A seek turn, after its [`seek_to`](Self::seek_to): the seek frame is
    /// due now (#6564).
    fn due_now(&mut self);
    /// Sends the next cached video frame to the video callback, or with
    /// `preload` to the seek or preload callback, if it is due.
    fn next_video(&mut self, preload: bool);
    fn next_audio(&mut self);
    /// Sends the first cached video frame to the preload callback.
    fn send_preload_frame(&mut self);
    /// The cursor reached the end of the frames.
    fn reach_end(&mut self) -> bool;
    /// The play request's loop flag, under the mutex.
    fn looping(&mut self) -> bool;
    /// Holds the last frame for one frame interval of libobs.
    fn hold(&mut self);
    /// Playback has ended.
    fn ended(&mut self) -> bool;
    /// `mp_control_end()` under the mutex.
    fn end(&mut self);
    /// The cursor's half of a restart before its seek to 0.
    fn begin_restart(&mut self) -> i64;
    /// `mp_control_begin_reset()` and the cursor's restart, under the mutex.
    fn restart(&mut self, offset: i64) -> Reset;
    /// A restart ends the pause.
    fn clear_pause(&mut self);
    /// `mp_control_stop_superseded()` under the mutex.
    fn stop_superseded(&mut self) -> bool;
    /// Calls the stop callback.
    fn report_stop(&mut self);
    /// The clock's step after a turn.
    fn advance(&mut self);
}

/// `mp_cache_thread_run()`: the thread's loop until a kill. `false` when the
/// decode or a wait failed; the cache then reports the stop.
pub fn run<H: CacheHost + ?Sized>(host: &mut H) -> bool {
    if !host.decode() {
        return false;
    }
    let facts = host.facts();

    loop {
        let State { active, pause } = host.state();
        let mut timeout = false;

        if !active || pause {
            if !host.wait() {
                return false;
            }
            if pause {
                host.reset_ts();
            }
        } else {
            timeout = host.sleep();
        }

        let turn = host.take();
        match turn.action {
            Action::Kill => return true,
            Action::Reset => {
                reset(host, &facts);
                continue;
            }
            Action::Seek => {
                host.seek_next_ts();
                host.seek_to(turn.seek_pos);
                // The seek frame is due now, not at the old next frame (#6564).
                host.due_now();
                // As in media.c, the seek frame is published only while paused.
                if turn.pause && facts.has_video && facts.has_seek_cb {
                    host.next_video(true);
                }
                continue;
            }
            Action::ResetTime => {
                host.reset_ts();
                continue;
            }
            Action::Pause => continue,
            Action::Run => {}
        }

        if turn.preload_frame && facts.has_video_frames {
            host.send_preload_frame();
        }

        // The frames are ready.
        if active && !timeout {
            if facts.has_video {
                host.next_video(false);
            }
            if facts.has_audio {
                host.next_audio();
            }
            if hold_last_frame(host, &facts) || eof(host, &facts) {
                continue;
            }
            host.advance();
        }
    }
}

/// `mp_cache_reset()`: restarts at frame 0 and reports a pending stop.
fn reset<H: CacheHost + ?Sized>(host: &mut H, facts: &Facts) {
    let offset = host.begin_restart();
    host.seek_to(0);
    let Reset { stopping, active } = host.restart(offset);
    host.clear_pause();

    if !active && facts.has_preload_cb {
        host.next_video(true);
    }

    // A Play after the stop was taken (Stop and Play on the same tick)
    // starts playback again: the stop is superseded and must not be
    // reported, or the source reports a playing media as ended (#7000).
    let stopping = stopping && !host.stop_superseded();
    if stopping && facts.has_stop_cb {
        host.report_stop();
    }
}

/// `mp_cache_eof()`: at the end of playback, ends it and restarts.
fn eof<H: CacheHost + ?Sized>(host: &mut H, facts: &Facts) -> bool {
    if !host.ended() {
        return false;
    }
    host.end();
    reset(host, facts);
    true
}

/// As in media.c: playback that ends without looping keeps its last frame up
/// until libobs has shown it, one frame interval of libobs after the cache
/// waited for that frame's own duration (see `cache-thread.c.h`).
fn hold_last_frame<H: CacheHost + ?Sized>(host: &mut H, facts: &Facts) -> bool {
    if !host.reach_end() {
        return false;
    }
    if host.looping() || !facts.has_video {
        return false;
    }
    host.hold();
    true
}
