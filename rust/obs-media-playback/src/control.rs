//! The requests to the media thread (`media-playback/control.h`, step 3c of
//! #7691): what `mp_media_play()`, `_stop()`, `_play_pause()`, `_seek()`,
//! `_preload_frame()` and the thread's kill ask of it, what one turn of the
//! thread takes from them and acts on, and what a reset and the end of
//! playback change.
//!
//! Plain state: `struct mp_media_control` lives in `struct mp_media`, and
//! `media.c.h` holds the media's mutex around every call. The thread, its
//! wakeups, the decoders and the callbacks stay in C.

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
    /// `mp_media_play()`.
    pub fn play(&mut self, looping: bool, reconnecting: bool) {
        let _ = (looping, reconnecting);
    }

    /// `mp_media_stop()`.
    pub fn stop(&mut self) {}

    /// `mp_media_play_pause()`.
    pub fn play_pause(&mut self, pause: bool) {
        let _ = pause;
    }

    /// `mp_media_seek()`, `pos_ms` in milliseconds.
    pub fn seek(&mut self, pos_ms: i64) {
        let _ = pos_ms;
    }

    /// `mp_media_preload_frame()`.
    pub fn preload_frame(&mut self) {}

    /// `mp_media_free()`.
    pub fn kill(&mut self) {}

    /// One turn of the media thread.
    pub fn take(&mut self) -> Turn {
        Turn::default()
    }

    /// `mp_media_reset()`: takes the pending stop.
    pub fn begin_reset(&mut self) -> Reset {
        Reset::default()
    }

    /// `mp_media_reset()`, after the reset.
    #[must_use]
    pub const fn stop_superseded(&self) -> bool {
        false
    }

    /// The end of the media. Returns whether it loops.
    pub fn end(&mut self) -> bool {
        false
    }

    /// FFmpeg's interrupt callback.
    #[must_use]
    pub const fn interrupted(&self) -> bool {
        false
    }
}
