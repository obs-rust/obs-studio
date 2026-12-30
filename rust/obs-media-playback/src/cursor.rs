//! The playback cursor of the preload cache's thread
//! (`media-playback/cursor.h`, step 5a of #7691): which cached frame plays
//! next, when it is due, and what a seek, a restart and the end of playback
//! change.
//!
//! Plain state over frames that are already decoded: `struct mp_cache_cursor`
//! is a view of the cursor fields of `struct mp_cache`. The thread, the
//! cache's mutex, its wakeups, the callbacks and the frame copies stay in
//! `cache.c.h`, which holds the mutex around each call that changes a next
//! timestamp (#8336). Every time is in nanoseconds, as in [`crate::clock`].

/// `struct mp_cache_cursor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cursor {
    /// The video frame shown now.
    pub cur_v_idx: usize,
    /// The audio segment played now.
    pub cur_a_idx: usize,
    /// The video frame to send next.
    pub next_v_idx: usize,
    /// The audio segment to send next.
    pub next_a_idx: usize,
    /// When the next video frame is due, in the cached frames' time.
    pub next_v_ts: i64,
    /// When the next audio segment is due.
    pub next_a_ts: i64,
    /// How long the last cached video frame lasts; set by the decode.
    pub final_v_duration: i64,
    /// How long the last cached audio segment lasts.
    pub final_a_duration: i64,
    /// The first turn at the end of playback has held the last frame.
    pub last_frame_held: bool,
    /// The playback clock, as in [`crate::clock`].
    pub play_sys_ts: i64,
    pub next_pts_ns: i64,
    pub next_ns: u64,
    pub start_ts: i64,
    pub base_ts: i64,
    /// The next frame is the one a seek stopped at.
    pub seek_next_ts: bool,
    pub eof: bool,
}

/// The cached frames of one stream, which the cursor only reads.
#[derive(Clone, Copy)]
pub struct Stream<'a> {
    /// The media has this stream.
    pub present: bool,
    /// The number of cached frames.
    pub count: usize,
    /// The timestamp of frame `i`, for `i` below `count`.
    pub timestamp: &'a dyn Fn(usize) -> u64,
}

/// `struct mp_cache_frames`: the cached video frames and audio segments.
#[derive(Clone, Copy)]
pub struct Frames<'a> {
    pub video: Stream<'a>,
    pub audio: Stream<'a>,
}

/// `enum mp_cache_send`: what the thread does with the next cached frame of
/// one stream.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Send {
    /// Nothing: it is not due yet, or none is left.
    #[default]
    None,
    /// To the video or audio callback; then [`Cursor::video_sent`] or
    /// [`Cursor::audio_sent`].
    Frame,
    /// A preloaded video frame to the seek callback.
    Seek,
    /// A preloaded video frame to the preload callback.
    Preload,
}

/// `struct mp_cache_next`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Next {
    pub send: Send,
    /// The cached frame to send.
    pub index: usize,
    /// The timestamp it is sent with.
    pub timestamp: u64,
}

// Stub (RED): the cursor changes nothing yet.
impl Cursor {
    pub fn seek(&mut self, _f: &Frames<'_>, _pos: i64, _media_duration: i64, _speed: i32) -> bool {
        false
    }

    pub fn next_video(
        &mut self,
        _f: &Frames<'_>,
        _preload: bool,
        _has_seek_cb: bool,
        _request_preload: bool,
        _base_sys_ts: i64,
    ) -> Next {
        Next::default()
    }

    pub fn video_sent(&mut self, _f: &Frames<'_>) {}

    pub fn next_audio(&mut self, _f: &Frames<'_>, _base_sys_ts: i64) -> Next {
        Next::default()
    }

    pub fn audio_sent(&mut self, _f: &Frames<'_>) {}

    pub fn reset_ts(&mut self, _f: &Frames<'_>, _now: u64) {}

    pub fn begin_restart(&mut self, _f: &Frames<'_>) -> i64 {
        0
    }

    pub fn restart(&mut self, _f: &Frames<'_>, _active: bool, _offset: i64, _now: u64) {}

    pub fn advance(&mut self, _f: &Frames<'_>) {}

    #[must_use]
    pub const fn ended(&self, _f: &Frames<'_>) -> bool {
        false
    }

    pub fn reach_end(&mut self, _f: &Frames<'_>) -> bool {
        false
    }

    pub fn hold(&mut self, _frame_interval_ns: u64) {}
}
