//! The requests to the media thread (`media-playback/control.h`, step 3c of
//! #7691) and to the preload cache's thread, which takes the same ones (step
//! 4b): what `mp_media_play()`, `_stop()`, `_play_pause()`, `_seek()`,
//! `_preload_frame()` and the thread's kill ask of it, what one turn of the
//! thread takes from them and acts on, and what a reset and the end of
//! playback change.
//!
//! Plain state: `struct mp_media_control` lives in `struct mp_media` and
//! `struct mp_cache`, and `media.c.h` and `cache.c.h` hold their mutex around
//! every call. The threads, their wakeups, the decoders and the callbacks stay
//! in C.

/// `struct mp_media_control`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Control {
    /// Playing: set by a play, cleared by a stop or the end of playback.
    pub active: bool,
    /// A stop the thread has not reported yet.
    pub stopping: bool,
    pub looping: bool,
    /// A reconnect: a failed open is not logged.
    pub reconnecting: bool,
    pub pause: bool,
    /// One-shot: restart the media.
    pub reset: bool,
    /// One-shot: end the thread.
    pub kill: bool,
    /// One-shot: send the preload frame.
    pub preload_frame: bool,
    /// One-shot: restart the clock after a pause.
    pub reset_ts: bool,
    /// One-shot: seek to `seek_pos`.
    pub seek: bool,
    /// The seek position, in microseconds of the media.
    pub seek_pos: i64,
}

/// `enum mp_control_action`: what one turn of the thread does, the first
/// that applies in this order.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Action {
    Kill,
    Reset,
    Seek,
    ResetTime,
    Pause,
    #[default]
    Run,
}

/// `struct mp_control_turn`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turn {
    pub action: Action,
    /// Taken in every turn; the thread acts on it in [`Action::Run`].
    pub preload_frame: bool,
    /// The pause request as this turn took it; the preload cache's seek
    /// uses it.
    pub pause: bool,
    /// Taken in every turn; the thread acts on it in [`Action::Seek`].
    pub seek_pos: i64,
}

/// `struct mp_control_reset`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reset {
    /// A stop was pending: the thread reports it unless a play followed.
    pub stopping: bool,
    pub active: bool,
}

impl Control {
    /// `mp_media_play()`. A play while playing restarts the media. A stop
    /// the thread has not handled yet still resets it, but playback starts
    /// again, so it must not report that it stopped.
    pub const fn play(&mut self, looping: bool, reconnecting: bool) {
        if self.active {
            self.reset = true;
        }
        self.stopping = false;
        self.looping = looping;
        self.active = true;
        self.reconnecting = reconnecting;
    }

    /// `mp_media_stop()`, only while playing.
    pub const fn stop(&mut self) {
        if self.active {
            self.reset = true;
            self.active = false;
            self.stopping = true;
        }
    }

    /// `mp_media_play_pause()`, only while playing. Unpausing restarts the
    /// clock.
    pub const fn play_pause(&mut self, pause: bool) {
        if self.active {
            self.pause = pause;
            self.reset_ts = !pause;
        }
    }

    /// `mp_media_seek()`, only while playing, `pos_ms` in milliseconds. A
    /// position whose microseconds do not fit an `i64` wraps; the C is
    /// undefined there.
    pub const fn seek(&mut self, pos_ms: i64) {
        if self.active {
            self.seek = true;
            self.seek_pos = pos_ms.wrapping_mul(1000);
        }
    }

    /// `mp_media_preload_frame()`.
    pub const fn preload_frame(&mut self) {
        self.preload_frame = true;
    }

    /// `mp_media_free()`: the thread ends at its next turn.
    pub const fn kill(&mut self) {
        self.kill = true;
    }

    /// One turn of the media thread: takes the one-shot commands and says
    /// which it acts on. The pause stays until a request changes it.
    pub const fn take(&mut self) -> Turn {
        let action = if self.kill {
            Action::Kill
        } else if self.reset {
            Action::Reset
        } else if self.seek {
            Action::Seek
        } else if self.reset_ts {
            Action::ResetTime
        } else if self.pause {
            Action::Pause
        } else {
            Action::Run
        };
        let turn = Turn {
            action,
            preload_frame: self.preload_frame,
            // RED stub: the pause request is not reported yet.
            pause: false,
            seek_pos: self.seek_pos,
        };
        self.reset = false;
        self.kill = false;
        self.preload_frame = false;
        self.seek = false;
        self.reset_ts = false;
        turn
    }

    /// `mp_media_reset()`: takes the pending stop.
    pub const fn begin_reset(&mut self) -> Reset {
        let reset = Reset {
            stopping: self.stopping,
            active: self.active,
        };
        self.stopping = false;
        reset
    }

    /// `mp_media_reset()`, after the reset: a play since the stop was taken
    /// (Stop and Play on the same tick) supersedes it, so it is not reported
    /// (#7000).
    #[must_use]
    pub const fn stop_superseded(&self) -> bool {
        self.active
    }

    /// The end of the media: without looping, playback stops. Returns
    /// whether it loops.
    pub const fn end(&mut self) -> bool {
        if !self.looping {
            self.active = false;
            self.stopping = true;
        }
        self.looping
    }

    /// FFmpeg's interrupt callback: the open or read is abandoned.
    #[must_use]
    pub const fn interrupted(&self) -> bool {
        self.kill || self.stopping
    }
}
