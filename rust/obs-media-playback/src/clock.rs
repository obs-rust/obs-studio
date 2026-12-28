//! The playback clock of the media thread (`media-playback/clock.h`, step 2
//! of #7691): when a decoded frame is due, the timestamp it is sent with, how
//! long the thread waits for the next one, and how the clock moves on after a
//! loop, a stall or the end of the file.
//!
//! Pure arithmetic on plain values. The thread, its lock, the system clock
//! and FFmpeg stay in `media.c.h`, which passes the fields in and stores what
//! comes back. All times are in nanoseconds unless a name says otherwise.
//!
//! The C does its signed arithmetic in `int64_t`, where an overflow is
//! undefined. Here every such step wraps, which is what the C compiles to on
//! the supported targets; casts between signed and unsigned keep the bits, as
//! the C's do.

/// A frame this far after the clock is a timestamp jump, not a late frame
/// (`MAX_TS_VAR`).
pub const MAX_TS_VAR: i64 = 2_000_000_000;

/// The longest the last frame is held when playback ends, the same limit as
/// the wait between two frames (`MAX_HOLD_NS`).
pub const MAX_HOLD_NS: i64 = 3_000_000_000;

/// Further behind its clock than this, the thread of a local file does not
/// catch up (#7602, `MAX_LAG_NS`).
pub const MAX_LAG_NS: i64 = 250_000_000;

/// A step of the clock longer than this is not waited for.
pub const MAX_ADVANCE_NS: i64 = 3_000_000_000;

/// The longest single wait, in milliseconds. A request wakes the thread
/// sooner; after a full one no frame is due yet.
pub const MAX_WAIT_MS: u32 = 200;

/// The earliest a frame is `i64::MAX` when none is ready.
pub const NO_FRAME: i64 = i64::MAX;

/// A decoded frame may be sent: it is ready and due at `next_pts_ns`, or so
/// far after it that its timestamps jumped. Always when every frame is
/// decoded (`full_decode`).
#[must_use]
pub const fn can_play(
    full_decode: bool,
    frame_ready: bool,
    frame_pts: i64,
    next_pts_ns: i64,
) -> bool {
    let _ = full_decode;
    let _ = frame_ready;
    let _ = frame_pts;
    let _ = next_pts_ns;
    // RED stub: not ported yet.
    false
}

/// Where the timestamps of one playback start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Anchor {
    /// The timestamps of the loops played before this one.
    pub base_ts: i64,
    /// The first timestamp of this loop.
    pub start_ts: i64,
    /// The system time this loop started at.
    pub play_sys_ts: i64,
    /// The system time the first media started at: timestamps count from it.
    pub base_sys_ts: i64,
}

/// The timestamp a frame decoded at `frame_pts` is sent with: the decoded
/// one when every frame is decoded, else its place in the playback.
#[must_use]
pub const fn frame_ts(full_decode: bool, frame_pts: i64, anchor: Anchor) -> u64 {
    let _ = full_decode;
    let _ = frame_pts;
    let _ = anchor;
    // RED stub: not ported yet.
    0
}

/// The earliest timestamp of the ready frames, [`NO_FRAME`] when none is.
#[must_use]
pub fn min_pts(video: Option<i64>, audio: Option<i64>) -> i64 {
    let _ = video;
    let _ = audio;
    // RED stub: not ported yet.
    0
}

/// The latest next timestamp of the streams the media has, 0 at the least.
#[must_use]
pub fn base_pts(video: Option<i64>, audio: Option<i64>) -> i64 {
    let _ = video;
    let _ = audio;
    // RED stub: not ported yet.
    0
}

/// How far the thread's clock moves on when the next frames are due at
/// `min_next_ns` after the last ones at `next_pts_ns`: the time between them,
/// 0 right after a seek, and 0 for a step back or one of more than 3 s, which
/// are timestamp jumps.
#[must_use]
pub const fn advance(min_next_ns: i64, next_pts_ns: i64, after_seek: bool) -> u64 {
    let _ = min_next_ns;
    let _ = next_pts_ns;
    let _ = after_seek;
    // RED stub: not ported yet.
    0
}

/// What the thread does before it sends the frames due at `next_ns`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wait {
    pub next_ns: u64,
    pub play_sys_ts: i64,
    /// Milliseconds to wait, 0 for none.
    pub wait_ms: u32,
    /// The wait was cut to [`MAX_WAIT_MS`]: no frame is due after it.
    pub timeout: bool,
}

/// What the thread does at `now` before it sends the frames due at
/// `next_ns`.
///
/// - A clock that has not started (`next_ns` 0) starts at `now`.
/// - A local file more than [`MAX_LAG_NS`] behind does not catch up: it goes
///   on from `now`, and its timestamps jump by more than [`MAX_TS_VAR`], on
///   which libobs re-anchors the source's video and audio together, as after
///   a restart or a seek (#7602). Catching up would send every missed frame
///   at once with timestamps long past, and picture and sound came apart by
///   about the stall.
/// - Else it waits until the frames are due, rounded to the millisecond, at
///   most [`MAX_WAIT_MS`] at a time.
#[must_use]
pub const fn wait(local_file: bool, now: u64, next_ns: u64, play_sys_ts: i64) -> Wait {
    let _ = local_file;
    let _ = now;
    // RED stub: not ported yet.
    Wait {
        next_ns,
        play_sys_ts,
        wait_ms: 0,
        timeout: false,
    }
}

/// How long the last frame is held when playback ends: until the next
/// frames would have been due (`base_pts` after `next_pts_ns`), and for
/// video also its output interval and two output frames (`frame_interval_ns`),
/// for libobs shows a buffered frame that long after it is output. Spans
/// below 0 or above [`MAX_HOLD_NS`] count as 0. `video_interval` is `None`
/// for a media without video.
#[must_use]
pub const fn hold(
    base_pts: i64,
    next_pts_ns: i64,
    video_interval: Option<i64>,
    frame_interval_ns: u64,
) -> i64 {
    let _ = base_pts;
    let _ = next_pts_ns;
    let _ = video_interval;
    let _ = frame_interval_ns;
    // RED stub: not ported yet.
    0
}

/// `base_ts` after a restart once the streams reached `next_ts`: the
/// timestamps sent so far count from `start_ts`, so they end at
/// `base_ts + next_ts - start_ts`, and the next loop goes on from there.
/// Adding `next_ts` alone started every loop late by the file's start time
/// (the decoder delay of an .mp3, or more). `start_ts` is [`NO_FRAME`] when
/// no frame was ready, and then counts as 0.
#[must_use]
pub const fn loop_base(base_ts: i64, next_ts: i64, start_ts: i64) -> i64 {
    let _ = base_ts;
    let _ = next_ts;
    let _ = start_ts;
    // RED stub: not ported yet.
    0
}

/// `next_ns` moved by `offset`, or 0 while the clock has not started.
#[must_use]
pub const fn shift(next_ns: u64, offset: i64) -> u64 {
    let _ = next_ns;
    let _ = offset;
    // RED stub: not ported yet.
    0
}

/// The position in milliseconds of the media at `base_pts`, at `speed`
/// percent, counted from the file's start time (`start_time`, in
/// microseconds) like the duration and seeks: the timestamps of an MPEG-TS
/// file can start anywhere. 0 at the least.
#[must_use]
pub const fn position_ms(base_pts: i64, speed: i32, start_time: i64) -> i64 {
    let _ = base_pts;
    let _ = speed;
    let _ = start_time;
    // RED stub: not ported yet.
    0
}
