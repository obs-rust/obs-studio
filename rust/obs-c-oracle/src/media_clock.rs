//! `oracle_*` build of `shared/media-playback/media-playback/clock.c.h`
//! (oracle/media_clock.c), the original C playback clock of the media thread.
//! Pure functions: no state, no lock.

use core::ffi::c_int;

/// `struct mp_clock_wait`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OracleClockWait {
    pub next_ns: u64,
    pub play_sys_ts: i64,
    pub wait_ms: u32,
    pub timeout: bool,
}

/// `struct mp_clock_seek`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OracleClockSeek {
    pub index: usize,
    pub next_ts: i64,
}

unsafe extern "C" {
    pub fn oracle_mp_clock_can_play(
        full_decode: bool,
        frame_ready: bool,
        frame_pts: i64,
        next_pts_ns: i64,
    ) -> bool;
    pub fn oracle_mp_clock_frame_ts(
        full_decode: bool,
        frame_pts: i64,
        base_ts: i64,
        start_ts: i64,
        play_sys_ts: i64,
        base_sys_ts: i64,
    ) -> u64;
    pub fn oracle_mp_clock_min_pts(
        video_ready: bool,
        video_pts: i64,
        audio_ready: bool,
        audio_pts: i64,
    ) -> i64;
    pub fn oracle_mp_clock_base_pts(
        has_video: bool,
        video_next_pts: i64,
        has_audio: bool,
        audio_next_pts: i64,
    ) -> i64;
    pub fn oracle_mp_clock_advance(min_next_ns: i64, next_pts_ns: i64, seek_next_ts: bool) -> u64;
    pub fn oracle_mp_clock_wait(
        is_local_file: bool,
        now: u64,
        next_ns: u64,
        play_sys_ts: i64,
    ) -> OracleClockWait;
    pub fn oracle_mp_clock_hold(
        base_pts: i64,
        next_pts_ns: i64,
        has_video: bool,
        video_interval: i64,
        frame_interval_ns: u64,
    ) -> i64;
    pub fn oracle_mp_clock_loop_base(base_ts: i64, next_ts: i64, start_ts: i64) -> i64;
    pub fn oracle_mp_clock_shift(next_ns: u64, offset: i64) -> u64;
    pub fn oracle_mp_clock_position_ms(base_pts: i64, speed: c_int, start_time: i64) -> i64;
    pub fn oracle_mp_clock_seek_ns(pos: i64, speed: c_int) -> i64;
    pub fn oracle_mp_clock_seek(
        timestamps: *const u64,
        stride: usize,
        count: usize,
        pos_ns: i64,
        final_duration: i64,
    ) -> OracleClockSeek;
    pub fn oracle_mp_clock_next_ts(
        next_ts: i64,
        has_next: bool,
        next_frame_ts: u64,
        frame_ts: u64,
        final_duration: i64,
    ) -> i64;
    pub fn oracle_mp_clock_cache_ts(decoded: u64, start_ns: i64) -> u64;
    pub fn oracle_mp_clock_duration(header_duration: i64, measured_duration: i64) -> i64;
    pub fn oracle_mp_clock_frames(
        nb_frames: i64,
        duration: i64,
        rate_num: c_int,
        rate_den: c_int,
        measured_frames: i64,
    ) -> i64;
    pub fn oracle_mp_clock_ready(
        has_video: bool,
        video_eof: bool,
        video_ready: bool,
        has_audio: bool,
        audio_eof: bool,
        audio_ready: bool,
    ) -> bool;
    pub fn oracle_mp_clock_ended(
        has_video: bool,
        video_left: bool,
        has_audio: bool,
        audio_left: bool,
    ) -> bool;
    pub fn oracle_mp_clock_before_seek_target(
        frame_ready: bool,
        next_pts: i64,
        seek_target_ns: i64,
    ) -> bool;
    /// `enum mp_clock_preload` as its `int` value: 0 none, 1 seek, 2 frame.
    pub fn oracle_mp_clock_preload_target(
        seek_next_ts: bool,
        has_seek_cb: bool,
        request_preload: bool,
    ) -> c_int;
    pub fn oracle_mp_clock_packet_ts(pts: i64, dts: i64) -> i64;
    pub fn oracle_mp_clock_packet_end(
        ts: i64,
        duration: i64,
        is_video: bool,
        frame_ticks: i64,
    ) -> i64;
    pub fn oracle_mp_clock_measured_end(end: i64, packet_end: i64) -> i64;
    pub fn oracle_mp_clock_measured_duration(measured_duration: i64, end: i64, start: i64) -> i64;
}
