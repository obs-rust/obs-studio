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

use crate::clock::{self, Anchor, Preload};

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

impl Cursor {
    /// The shown video frame is past the last one.
    const fn video_ended(&self, f: &Frames<'_>) -> bool {
        self.cur_v_idx == f.video.count
    }

    const fn audio_ended(&self, f: &Frames<'_>) -> bool {
        self.cur_a_idx == f.audio.count
    }

    /// The earliest next timestamp of the streams with a frame left.
    fn next_min_pts(&self, f: &Frames<'_>) -> i64 {
        clock::min_pts(
            (f.video.present && !self.video_ended(f)).then_some(self.next_v_ts),
            (f.audio.present && !self.audio_ended(f)).then_some(self.next_a_ts),
        )
    }

    /// The playback position: the latest next timestamp.
    fn base_pts(&self, f: &Frames<'_>) -> i64 {
        clock::base_pts(
            f.video.present.then_some(self.next_v_ts),
            f.audio.present.then_some(self.next_a_ts),
        )
    }

    /// The timestamp a cached frame at `timestamp` is sent with.
    const fn frame_ts(&self, timestamp: u64, base_sys_ts: i64) -> u64 {
        clock::frame_ts(
            false,
            timestamp as i64,
            Anchor {
                base_ts: self.base_ts,
                start_ts: self.start_ts,
                play_sys_ts: self.play_sys_ts,
                base_sys_ts,
            },
        )
    }

    /// A seek to `pos` (in microseconds of the media) at `speed` percent:
    /// both streams move to the first cached frame at or after it. `false`,
    /// and nothing changes, past `media_duration`.
    pub fn seek(&mut self, f: &Frames<'_>, pos: i64, media_duration: i64, speed: i32) -> bool {
        if pos > media_duration {
            return false;
        }
        let pos_ns = clock::seek_ns(pos, speed);
        let mut new_v_idx = 0;
        let mut new_a_idx = 0;
        if f.video.present
            && let Some(seek) = clock::seek(
                f.video.count,
                f.video.timestamp,
                pos_ns,
                self.final_v_duration,
            )
        {
            new_v_idx = seek.index;
            self.next_v_ts = seek.next_ts;
        }
        if f.audio.present
            && let Some(seek) = clock::seek(
                f.audio.count,
                f.audio.timestamp,
                pos_ns,
                self.final_a_duration,
            )
        {
            new_a_idx = seek.index;
            self.next_a_ts = seek.next_ts;
        }
        self.cur_v_idx = new_v_idx;
        self.next_v_idx = new_v_idx;
        self.cur_a_idx = new_a_idx;
        self.next_a_idx = new_a_idx;
        true
    }

    /// The next video frame. `preload`: it is published, not played, to the
    /// seek or preload callback ([`clock::preload_target`]). At the end of
    /// the frames the shown frame moves past the last one once it is due.
    pub fn next_video(
        &mut self,
        f: &Frames<'_>,
        preload: bool,
        has_seek_cb: bool,
        request_preload: bool,
        base_sys_ts: i64,
    ) -> Next {
        let can_play = clock::can_play(
            false,
            !self.video_ended(f),
            self.next_v_ts,
            self.next_pts_ns,
        );
        if self.next_v_idx == f.video.count {
            if can_play {
                self.cur_v_idx = self.next_v_idx;
            }
            return Next::default();
        }
        let index = self.next_v_idx;
        let send = if !preload {
            if can_play { Send::Frame } else { Send::None }
        } else {
            match clock::preload_target(self.seek_next_ts, has_seek_cb, request_preload) {
                Preload::Seek => Send::Seek,
                Preload::Frame => Send::Preload,
                Preload::None => Send::None,
            }
        };
        Next {
            send,
            index,
            timestamp: self.frame_ts((f.video.timestamp)(index), base_sys_ts),
        }
    }

    /// After [`Send::Frame`] of [`Cursor::next_video`]: moves on to the next
    /// video frame.
    pub fn video_sent(&mut self, f: &Frames<'_>) {
        let frame_ts = (f.video.timestamp)(self.next_v_idx);
        if self.cur_v_idx < self.next_v_idx {
            self.cur_v_idx += 1;
        }
        self.next_v_idx += 1;
        let next = (self.next_v_idx < f.video.count).then(|| (f.video.timestamp)(self.next_v_idx));
        self.next_v_ts = clock::next_ts(self.next_v_ts, next, frame_ts, self.final_v_duration);
    }

    /// The next audio segment; never preloaded.
    pub fn next_audio(&mut self, f: &Frames<'_>, base_sys_ts: i64) -> Next {
        let can_play = clock::can_play(
            false,
            !self.audio_ended(f),
            self.next_a_ts,
            self.next_pts_ns,
        );
        if self.next_a_idx == f.audio.count {
            if can_play {
                self.cur_a_idx = self.next_a_idx;
            }
            return Next::default();
        }
        if !can_play {
            return Next::default();
        }
        let index = self.next_a_idx;
        Next {
            send: Send::Frame,
            index,
            timestamp: self.frame_ts((f.audio.timestamp)(index), base_sys_ts),
        }
    }

    /// After [`Send::Frame`] of [`Cursor::next_audio`].
    pub fn audio_sent(&mut self, f: &Frames<'_>) {
        let frame_ts = (f.audio.timestamp)(self.next_a_idx);
        if self.cur_a_idx < self.next_a_idx {
            self.cur_a_idx += 1;
        }
        self.next_a_idx += 1;
        let next = (self.next_a_idx < f.audio.count).then(|| (f.audio.timestamp)(self.next_a_idx));
        self.next_a_ts = clock::next_ts(self.next_a_ts, next, frame_ts, self.final_a_duration);
    }

    /// After a pause, or a turn that asks for it: the clock starts again at
    /// `now` from the current position.
    pub fn reset_ts(&mut self, f: &Frames<'_>, now: u64) {
        self.base_ts = self.base_ts.wrapping_add(self.base_pts(f));
        self.play_sys_ts = now as i64;
        self.next_pts_ns = self.next_min_pts(f);
        self.start_ts = self.next_pts_ns;
        self.next_ns = 0;
    }

    /// The start of a restart, before the seek to 0: the timestamps sent so
    /// far go into `base_ts`. Returns how far the clock was behind the
    /// position, for [`Cursor::restart`].
    pub fn begin_restart(&mut self, f: &Frames<'_>) -> i64 {
        let next_ts = self.base_pts(f);
        let offset = next_ts.wrapping_sub(self.next_pts_ns);
        self.eof = false;
        self.base_ts = self.base_ts.wrapping_add(next_ts);
        self.seek_next_ts = false;
        offset
    }

    /// The rest of a restart, after the seek to 0: frame 0 of each stream
    /// plays next (#8337), and the clock goes on from `offset` while playing
    /// (`active`), else starts again at `now`. A stream that decoded to no
    /// frames stays at its end.
    pub fn restart(&mut self, f: &Frames<'_>, active: bool, offset: i64, now: u64) {
        if f.video.present && f.video.count > 0 {
            self.cur_v_idx = 0;
            self.next_v_idx = 0;
            self.next_v_ts = (f.video.timestamp)(0) as i64;
        }
        if f.audio.present && f.audio.count > 0 {
            self.cur_a_idx = 0;
            self.next_a_idx = 0;
            self.next_a_ts = (f.audio.timestamp)(0) as i64;
        }
        self.next_pts_ns = self.next_min_pts(f);
        self.start_ts = self.next_pts_ns;
        if active {
            if self.play_sys_ts == 0 {
                self.play_sys_ts = now as i64;
            }
            self.next_ns = clock::shift(self.next_ns, offset);
        } else {
            self.play_sys_ts = now as i64;
            self.next_ns = 0;
        }
    }

    /// After the frames of one turn are sent: the clock moves on to the next
    /// frames.
    pub fn advance(&mut self, f: &Frames<'_>) {
        let min_next_ns = self.next_min_pts(f);
        self.next_ns = self.next_ns.wrapping_add(clock::advance(
            min_next_ns,
            self.next_pts_ns,
            self.seek_next_ts,
        ));
        self.seek_next_ts = false;
        self.next_pts_ns = min_next_ns;
    }

    /// Every stream has sent its last frame.
    #[must_use]
    pub const fn ended(&self, f: &Frames<'_>) -> bool {
        clock::ended(
            if f.video.present {
                Some(!self.video_ended(f))
            } else {
                None
            },
            if f.audio.present {
                Some(!self.audio_ended(f))
            } else {
                None
            },
        )
    }

    /// The first turn at the end of playback: `true` once, until playback is
    /// no longer at its end.
    pub fn reach_end(&mut self, f: &Frames<'_>) -> bool {
        if !self.ended(f) {
            self.last_frame_held = false;
            return false;
        }
        if self.last_frame_held {
            return false;
        }
        self.last_frame_held = true;
        true
    }

    /// Holds the last video frame until libobs has shown it: the clock waits
    /// one frame interval of the video and two output frames of
    /// `frame_interval_ns`. The cache has already waited for the last frame's
    /// own duration, so no span is left before it.
    pub fn hold(&mut self, frame_interval_ns: u64) {
        let hold = clock::hold(0, 0, Some(self.final_v_duration), frame_interval_ns);
        self.next_ns = self.next_ns.wrapping_add(hold as u64);
    }
}
