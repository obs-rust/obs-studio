//! The functions of `media-playback/clock.h`, which `media.c.h` calls in the
//! hybrid build. Plain values in and out; see [`crate::clock`].

use crate::clock::{self, Anchor};

/// The video and audio values of one pair of `clock.h` arguments, `None` for
/// a stream that does not count.
const fn streams(
    video: bool,
    video_ts: i64,
    audio: bool,
    audio_ts: i64,
) -> (Option<i64>, Option<i64>) {
    (
        if video { Some(video_ts) } else { None },
        if audio { Some(audio_ts) } else { None },
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_clock_can_play(
    full_decode: bool,
    frame_ready: bool,
    frame_pts: i64,
    next_pts_ns: i64,
) -> bool {
    clock::can_play(full_decode, frame_ready, frame_pts, next_pts_ns)
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_clock_frame_ts(
    full_decode: bool,
    frame_pts: i64,
    base_ts: i64,
    start_ts: i64,
    play_sys_ts: i64,
    base_sys_ts: i64,
) -> u64 {
    clock::frame_ts(
        full_decode,
        frame_pts,
        Anchor {
            base_ts,
            start_ts,
            play_sys_ts,
            base_sys_ts,
        },
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_clock_min_pts(
    video_ready: bool,
    video_pts: i64,
    audio_ready: bool,
    audio_pts: i64,
) -> i64 {
    let (video, audio) = streams(video_ready, video_pts, audio_ready, audio_pts);
    clock::min_pts(video, audio)
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_clock_base_pts(
    has_video: bool,
    video_next_pts: i64,
    has_audio: bool,
    audio_next_pts: i64,
) -> i64 {
    let (video, audio) = streams(has_video, video_next_pts, has_audio, audio_next_pts);
    clock::base_pts(video, audio)
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_clock_advance(min_next_ns: i64, next_pts_ns: i64, seek_next_ts: bool) -> u64 {
    clock::advance(min_next_ns, next_pts_ns, seek_next_ts)
}

/// `struct mp_clock_wait`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MpClockWait {
    pub next_ns: u64,
    pub play_sys_ts: i64,
    pub wait_ms: u32,
    pub timeout: bool,
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_clock_wait(
    is_local_file: bool,
    now: u64,
    next_ns: u64,
    play_sys_ts: i64,
) -> MpClockWait {
    let wait = clock::wait(is_local_file, now, next_ns, play_sys_ts);
    MpClockWait {
        next_ns: wait.next_ns,
        play_sys_ts: wait.play_sys_ts,
        wait_ms: wait.wait_ms,
        timeout: wait.timeout,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_clock_hold(
    base_pts: i64,
    next_pts_ns: i64,
    has_video: bool,
    video_interval: i64,
    frame_interval_ns: u64,
) -> i64 {
    let interval = if has_video {
        Some(video_interval)
    } else {
        None
    };
    clock::hold(base_pts, next_pts_ns, interval, frame_interval_ns)
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_clock_loop_base(base_ts: i64, next_ts: i64, start_ts: i64) -> i64 {
    clock::loop_base(base_ts, next_ts, start_ts)
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_clock_shift(next_ns: u64, offset: i64) -> u64 {
    clock::shift(next_ns, offset)
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_clock_position_ms(
    base_pts: i64,
    speed: core::ffi::c_int,
    start_time: i64,
) -> i64 {
    clock::position_ms(base_pts, speed, start_time)
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_clock_seek_ns(pos: i64, speed: core::ffi::c_int) -> i64 {
    clock::seek_ns(pos, speed)
}

/// `struct mp_clock_seek`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MpClockSeek {
    pub index: usize,
    pub next_ts: i64,
}

/// # Safety
///
/// For each `i` below `count`, `timestamps` plus `i * stride` bytes is an
/// aligned, readable `u64`: the timestamp field of the first of `count`
/// frames that are `stride` bytes apart.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_clock_seek(
    timestamps: *const u64,
    stride: usize,
    count: usize,
    pos_ns: i64,
    final_duration: i64,
) -> MpClockSeek {
    let timestamp = |i: usize| {
        // SAFETY: i < count; the caller's contract covers it.
        unsafe { timestamps.byte_add(i * stride).read() }
    };
    let seek = clock::seek(count, timestamp, pos_ns, final_duration).unwrap_or_default();
    MpClockSeek {
        index: seek.index,
        next_ts: seek.next_ts,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_clock_next_ts(
    next_ts: i64,
    has_next: bool,
    next_frame_ts: u64,
    frame_ts: u64,
    final_duration: i64,
) -> i64 {
    let next = if has_next { Some(next_frame_ts) } else { None };
    clock::next_ts(next_ts, next, frame_ts, final_duration)
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_clock_cache_ts(decoded: u64, start_ns: i64) -> u64 {
    clock::cache_ts(decoded, start_ns)
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_clock_duration(header_duration: i64, measured_duration: i64) -> i64 {
    clock::duration(header_duration, measured_duration)
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_clock_frames(
    nb_frames: i64,
    duration: i64,
    rate_num: core::ffi::c_int,
    rate_den: core::ffi::c_int,
    measured_frames: i64,
) -> i64 {
    clock::frames(nb_frames, duration, rate_num, rate_den, measured_frames)
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_clock_ready(
    has_video: bool,
    video_eof: bool,
    video_ready: bool,
    has_audio: bool,
    audio_eof: bool,
    audio_ready: bool,
) -> bool {
    let stream = |has: bool, eof: bool, frame_ready: bool| {
        has.then_some(clock::Decoder { eof, frame_ready })
    };
    clock::ready(
        stream(has_video, video_eof, video_ready),
        stream(has_audio, audio_eof, audio_ready),
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_clock_ended(
    has_video: bool,
    video_left: bool,
    has_audio: bool,
    audio_left: bool,
) -> bool {
    clock::ended(
        has_video.then_some(video_left),
        has_audio.then_some(audio_left),
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_clock_before_seek_target(
    frame_ready: bool,
    next_pts: i64,
    seek_target_ns: i64,
) -> bool {
    clock::before_seek_target(frame_ready, next_pts, seek_target_ns)
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_clock_preload_target(
    seek_next_ts: bool,
    has_seek_cb: bool,
    request_preload: bool,
) -> clock::Preload {
    clock::preload_target(seek_next_ts, has_seek_cb, request_preload)
}

/// `MP_CLOCK_NO_PTS` (`AV_NOPTS_VALUE`) as `None`.
const fn pts(value: i64) -> Option<i64> {
    if value == crate::decode::NO_PTS {
        None
    } else {
        Some(value)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_clock_packet_ts(pts_: i64, dts: i64) -> i64 {
    match clock::packet_ts(pts(pts_), pts(dts)) {
        Some(ts) => ts,
        None => crate::decode::NO_PTS,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_clock_packet_end(
    ts: i64,
    duration: i64,
    is_video: bool,
    frame_ticks: i64,
) -> i64 {
    clock::packet_end(ts, duration, is_video, frame_ticks)
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_clock_measured_end(end: i64, packet_end: i64) -> i64 {
    clock::measured_end(pts(end), packet_end)
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_clock_measured_duration(measured_duration: i64, end: i64, start: i64) -> i64 {
    clock::measured_duration(measured_duration, pts(end), start)
}
