//! The playback clock of the media thread (`media-playback/clock.h`, step 2
//! of #7691): when a decoded frame is due, the timestamp it is sent with, how
//! long the thread waits for the next one, and how the clock moves on after a
//! loop, a stall or the end of the file. The preload cache's thread uses it
//! too (step 4), with [`seek`], [`next_ts`] and [`cache_ts`] for its cached
//! frames. [`duration`] and [`frames`] answer `mp_media_get_duration()` and
//! `mp_media_get_frames()` (step 3b), and [`packet_ts`], [`packet_end`],
//! [`measured_end`] and [`measured_duration`] measure the duration that
//! `duration` and `frames` take where it is longer (step 3f). [`ready`], [`ended`],
//! [`before_seek_target`] and [`preload_target`] decide which frames both
//! threads send and when the media ends (step 3e).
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
    if full_decode {
        return frame_ready;
    }
    frame_ready && (frame_pts <= next_pts_ns || frame_pts.wrapping_sub(next_pts_ns) > MAX_TS_VAR)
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
    if full_decode {
        return frame_pts as u64;
    }
    anchor
        .base_ts
        .wrapping_add(frame_pts)
        .wrapping_sub(anchor.start_ts)
        .wrapping_add(anchor.play_sys_ts)
        .wrapping_sub(anchor.base_sys_ts) as u64
}

/// The earliest timestamp of the ready frames, [`NO_FRAME`] when none is.
#[must_use]
pub fn min_pts(video: Option<i64>, audio: Option<i64>) -> i64 {
    video.into_iter().chain(audio).fold(NO_FRAME, i64::min)
}

/// The latest next timestamp of the streams the media has, 0 at the least.
#[must_use]
pub fn base_pts(video: Option<i64>, audio: Option<i64>) -> i64 {
    video.into_iter().chain(audio).fold(0, i64::max)
}

/// How far the thread's clock moves on when the next frames are due at
/// `min_next_ns` after the last ones at `next_pts_ns`: the time between them,
/// 0 right after a seek, and 0 for a step back or one of more than 3 s, which
/// are timestamp jumps.
#[must_use]
pub const fn advance(min_next_ns: i64, next_pts_ns: i64, after_seek: bool) -> u64 {
    let delta = min_next_ns.wrapping_sub(next_pts_ns);
    if after_seek || delta < 0 || delta > MAX_ADVANCE_NS {
        0
    } else {
        delta as u64
    }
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
    let mut wait = Wait {
        next_ns,
        play_sys_ts,
        wait_ms: 0,
        timeout: false,
    };
    if next_ns == 0 {
        wait.next_ns = now;
    } else if local_file && now > next_ns.wrapping_add(MAX_LAG_NS as u64) {
        let lag = now.wrapping_sub(next_ns) as i64;
        wait.play_sys_ts = play_sys_ts.wrapping_add(lag.wrapping_add(MAX_TS_VAR + MAX_LAG_NS));
        wait.next_ns = now;
    } else if next_ns > now {
        // Truncated to 32 bits, as the C's cast: a wait of more than about
        // 49 days ends early.
        let ms = ((next_ns - now).wrapping_add(500_000) / 1_000_000) as u32;
        if ms > 0 {
            wait.timeout = ms > MAX_WAIT_MS;
            wait.wait_ms = if wait.timeout { MAX_WAIT_MS } else { ms };
        }
    }
    wait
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
    let mut hold = base_pts.wrapping_sub(next_pts_ns);
    if hold < 0 || hold > MAX_HOLD_NS {
        hold = 0;
    }
    if let Some(interval) = video_interval {
        let interval = if interval < 0 || interval > MAX_HOLD_NS {
            0
        } else {
            interval
        };
        hold = hold.wrapping_add(interval.wrapping_add((frame_interval_ns as i64).wrapping_mul(2)));
    }
    hold
}

/// `base_ts` after a restart once the streams reached `next_ts`: the
/// timestamps sent so far count from `start_ts`, so they end at
/// `base_ts + next_ts - start_ts`, and the next loop goes on from there.
/// Adding `next_ts` alone started every loop late by the file's start time
/// (the decoder delay of an .mp3, or more). `start_ts` is [`NO_FRAME`] when
/// no frame was ready, and then counts as 0.
#[must_use]
pub const fn loop_base(base_ts: i64, next_ts: i64, start_ts: i64) -> i64 {
    let played_from = if start_ts <= next_ts { start_ts } else { 0 };
    base_ts.wrapping_add(next_ts.wrapping_sub(played_from))
}

/// `next_ns` moved by `offset`, or 0 while the clock has not started.
#[must_use]
pub const fn shift(next_ns: u64, offset: i64) -> u64 {
    if next_ns == 0 {
        0
    } else {
        next_ns.wrapping_add(offset as u64)
    }
}

/// The position in milliseconds of the media at `base_pts`, at `speed`
/// percent, counted from the file's start time (`start_time`, in
/// microseconds) like the duration and seeks: the timestamps of an MPEG-TS
/// file can start anywhere. 0 at the least.
#[must_use]
pub const fn position_ms(base_pts: i64, speed: i32, start_time: i64) -> i64 {
    let t = base_pts.wrapping_mul(speed as i64) / 100_000_000 - start_time / 1000;
    if t > 0 { t } else { 0 }
}

// The duration and frame count of `mp_media_get_duration()` and
// `mp_media_get_frames()` (`media.c.h`). Durations are in `AV_TIME_BASE`
// units (microseconds), which `media.c.h` checks at compile time.

/// The duration of the media in microseconds: the header's (0 for none), or
/// the measured one where that is longer.
#[must_use]
pub const fn duration(header_duration: i64, measured_duration: i64) -> i64 {
    if measured_duration > header_duration {
        measured_duration
    } else {
        header_duration
    }
}

/// The number of video frames: the header's count, or where it has none (0
/// or less) an estimate from `duration` in microseconds and the average frame
/// rate `rate_num / rate_den`; `measured_frames` where that is larger.
///
/// An estimate that is no number or does not fit an `i64` (a rate of 0/0,
/// which FFmpeg reports for a stream without an average rate, or n/0) counts
/// as 0, so the measured count stands. The C converts it to `int64_t`, which
/// is undefined; on x86-64 that gives `INT64_MIN`, so the measured count
/// stands there too.
#[must_use]
pub fn frames(
    nb_frames: i64,
    duration: i64,
    rate_num: i32,
    rate_den: i32,
    measured_frames: i64,
) -> i64 {
    /// 2^63, the first double past `i64::MAX`.
    const PAST_I64: f64 = 9_223_372_036_854_775_808.0;

    let frames = if nb_frames > 0 {
        nb_frames
    } else {
        // The C's order of operations, so the rounding is the same.
        let estimate =
            (duration as f64 / 1_000_000.0 * f64::from(rate_num) / f64::from(rate_den)).ceil();
        if (-PAST_I64..PAST_I64).contains(&estimate) {
            estimate as i64
        } else {
            0
        }
    };
    if frames > measured_frames {
        frames
    } else {
        measured_frames
    }
}

// The duration measurement of a Stinger's file
// (`mp_media_measure_duration()` in `media.c.h`), packet by packet. The
// demuxing and the rescales between time bases stay in C.

/// The timestamp of a packet: its pts, or its dts where it has no pts.
#[must_use]
pub const fn packet_ts(pts: Option<i64>, dts: Option<i64>) -> Option<i64> {
    match pts {
        Some(pts) => Some(pts),
        None => dts,
    }
}

/// Where a packet at `ts` lasting `duration` ends, in its stream's time base.
/// A video packet without a duration (0 or less) lasts one frame,
/// `frame_ticks` (0 where the stream has no frame rate). No packet lasts less
/// than 0.
#[must_use]
pub const fn packet_end(ts: i64, duration: i64, is_video: bool, frame_ticks: i64) -> i64 {
    let duration = if is_video && duration <= 0 {
        frame_ticks
    } else {
        duration
    };
    ts.wrapping_add(if duration < 0 { 0 } else { duration })
}

/// The end of the media so far (`None` before the first packet) after a
/// packet that ends at `packet_end`, both in microseconds: the later of the
/// two.
#[must_use]
pub const fn measured_end(end: Option<i64>, packet_end: i64) -> i64 {
    match end {
        Some(end) if end >= packet_end => end,
        _ => packet_end,
    }
}

/// The measured duration once every packet is read: from the file's `start`
/// time to `end`, both in microseconds. `measured_duration` where nothing
/// ended after the start.
#[must_use]
pub const fn measured_duration(measured_duration: i64, end: Option<i64>, start: i64) -> i64 {
    match end {
        Some(end) if end > start => end.wrapping_sub(start),
        _ => measured_duration,
    }
}

// The preload cache (`cache.c.h`). Its cached frames count from 0, like the
// media time and seek positions.

/// A seek position `pos` in microseconds as a cached frame timestamp:
/// decoded pts are in nanoseconds and scaled by `speed` percent. A speed of 0
/// or less counts as 100.
#[must_use]
pub const fn seek_ns(pos: i64, speed: i32) -> i64 {
    let pos_ns = pos.wrapping_mul(1000);
    if speed > 0 {
        pos_ns.wrapping_mul(100) / speed as i64
    } else {
        pos_ns
    }
}

/// Where a seek lands in the cached frames.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seek {
    /// The first frame at or after the position, else the last.
    pub index: usize,
    /// When the frame after it is due: its timestamp, or for the last frame
    /// its own plus the duration of the last frame.
    pub next_ts: i64,
}

/// Where a seek to `pos_ns` lands in `count` cached frames, the timestamp of
/// frame `i` being `timestamp(i)`; `final_duration` is how long the last one
/// lasts. `None` without frames.
#[must_use]
pub fn seek(
    count: usize,
    timestamp: impl Fn(usize) -> u64,
    pos_ns: i64,
    final_duration: i64,
) -> Option<Seek> {
    if count == 0 {
        return None;
    }
    // The first frame at or after pos_ns, else the last; the timestamps are
    // read as signed, as the C's casts do.
    let index = (0..count)
        .find(|&i| timestamp(i) as i64 >= pos_ns)
        .unwrap_or(count - 1);
    let next_ts = if index + 1 == count {
        (timestamp(index) as i64).wrapping_add(final_duration)
    } else {
        timestamp(index + 1) as i64
    };
    Some(Seek { index, next_ts })
}

/// `next_ts` after the cached frame at `frame_ts` is sent: moved by the
/// distance to the next frame (at `next_frame_ts`), or by `final_duration`
/// after the last one (`next_frame_ts` `None`).
#[must_use]
pub const fn next_ts(
    next_ts: i64,
    next_frame_ts: Option<u64>,
    frame_ts: u64,
    final_duration: i64,
) -> i64 {
    let offset = match next_frame_ts {
        Some(next) => next.wrapping_sub(frame_ts) as i64,
        None => final_duration,
    };
    next_ts.wrapping_add(offset)
}

/// A decoded timestamp counted from the file's start time (`start_ns`), 0 at
/// the least: the decoded timestamps of an MPEG-TS file can start anywhere.
#[must_use]
pub const fn cache_ts(decoded: u64, start_ns: i64) -> u64 {
    if decoded as i64 > start_ns {
        decoded.wrapping_sub(start_ns as u64)
    } else {
        0
    }
}

/// What one stream's decoder has at a turn of the thread, for [`ready`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Decoder {
    /// It read the end of the file.
    pub eof: bool,
    /// It has a decoded frame that was not sent yet.
    pub frame_ready: bool,
}

/// Every stream the media has (`Some`) has a frame ready or has reached its
/// end of file: the thread can start, or go on, with the frames it has
/// (`mp_media_ready_to_start()`).
#[must_use]
pub const fn ready(video: Option<Decoder>, audio: Option<Decoder>) -> bool {
    const fn settled(stream: Option<Decoder>) -> bool {
        match stream {
            Some(d) => d.eof || d.frame_ready,
            None => true,
        }
    }
    settled(video) && settled(audio)
}

/// Every stream the media has (`Some`) has ended: none has a frame left
/// (`Some(true)`). The media thread asks whether a decoded frame is ready,
/// the preload cache whether a cached frame is left.
#[must_use]
pub const fn ended(video_left: Option<bool>, audio_left: Option<bool>) -> bool {
    !matches!(video_left, Some(true)) && !matches!(audio_left, Some(true))
}

/// An exact seek decodes from the keyframe before its target, for the later
/// frames need it, but drops each ready frame that ends (`next_pts`) at or
/// before the target.
#[must_use]
pub const fn before_seek_target(frame_ready: bool, next_pts: i64, seek_target_ns: i64) -> bool {
    frame_ready && next_pts <= seek_target_ns
}

/// `enum mp_clock_preload`: where a preloaded video frame goes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preload {
    /// Nowhere: the source asks for its preload frames itself.
    #[default]
    None,
    /// The seek callback: the frame a seek stopped at.
    Seek,
    /// The preload callback.
    Frame,
}

/// The frame after a seek (`seek_next_ts`) goes to the seek callback where
/// there is one. Otherwise the frame goes to the preload callback, unless the
/// source asks for its preload frames itself (`request_preload`).
#[must_use]
pub const fn preload_target(
    seek_next_ts: bool,
    has_seek_cb: bool,
    request_preload: bool,
) -> Preload {
    if seek_next_ts && has_seek_cb {
        Preload::Seek
    } else if !request_preload {
        Preload::Frame
    } else {
        Preload::None
    }
}
