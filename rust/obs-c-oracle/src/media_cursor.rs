//! `oracle_*` build of `shared/media-playback/media-playback/cursor.c.h`
//! (oracle/media_cursor.c), the original C playback cursor of the preload
//! cache, on the original clock (oracle/media_clock.c). Plain state on a
//! caller's struct: no lock, no thread. The structs mirror `cursor.h`; the
//! send is a `u32` here, so any value the C returns can be compared.

/// `struct mp_cache_cursor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OracleCursor {
    pub cur_v_idx: usize,
    pub cur_a_idx: usize,
    pub next_v_idx: usize,
    pub next_a_idx: usize,
    pub next_v_ts: i64,
    pub next_a_ts: i64,
    pub final_v_duration: i64,
    pub final_a_duration: i64,
    pub last_frame_held: bool,
    pub play_sys_ts: i64,
    pub next_pts_ns: i64,
    pub next_ns: u64,
    pub start_ts: i64,
    pub base_ts: i64,
    pub seek_next_ts: bool,
    pub eof: bool,
}

/// `struct mp_cache_frames`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct OracleFrames {
    pub has_video: bool,
    pub v_timestamps: *const u64,
    pub v_stride: usize,
    pub v_count: usize,
    pub has_audio: bool,
    pub a_timestamps: *const u64,
    pub a_stride: usize,
    pub a_count: usize,
}

/// `struct mp_cache_next`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OracleNext {
    pub send: u32,
    pub index: usize,
    pub timestamp: u64,
}

unsafe extern "C" {
    pub fn oracle_mp_cache_cursor_seek(
        cur: *mut OracleCursor,
        f: *const OracleFrames,
        pos: i64,
        media_duration: i64,
        speed: core::ffi::c_int,
    ) -> bool;
    pub fn oracle_mp_cache_cursor_next_video(
        cur: *mut OracleCursor,
        f: *const OracleFrames,
        preload: bool,
        has_seek_cb: bool,
        request_preload: bool,
        base_sys_ts: i64,
    ) -> OracleNext;
    pub fn oracle_mp_cache_cursor_video_sent(cur: *mut OracleCursor, f: *const OracleFrames);
    pub fn oracle_mp_cache_cursor_next_audio(
        cur: *mut OracleCursor,
        f: *const OracleFrames,
        base_sys_ts: i64,
    ) -> OracleNext;
    pub fn oracle_mp_cache_cursor_audio_sent(cur: *mut OracleCursor, f: *const OracleFrames);
    pub fn oracle_mp_cache_cursor_reset_ts(
        cur: *mut OracleCursor,
        f: *const OracleFrames,
        now: u64,
    );
    pub fn oracle_mp_cache_cursor_begin_restart(
        cur: *mut OracleCursor,
        f: *const OracleFrames,
    ) -> i64;
    pub fn oracle_mp_cache_cursor_restart(
        cur: *mut OracleCursor,
        f: *const OracleFrames,
        active: bool,
        offset: i64,
        now: u64,
    );
    pub fn oracle_mp_cache_cursor_advance(cur: *mut OracleCursor, f: *const OracleFrames);
    pub fn oracle_mp_cache_cursor_ended(cur: *const OracleCursor, f: *const OracleFrames) -> bool;
    pub fn oracle_mp_cache_cursor_reach_end(cur: *mut OracleCursor, f: *const OracleFrames)
    -> bool;
    pub fn oracle_mp_cache_cursor_hold(cur: *mut OracleCursor, frame_interval_ns: u64);
    /// The sizes and field offsets of `cursor.h`'s structs, as the C
    /// compiler lays them out (see oracle/media_cursor.c).
    pub fn oracle_mp_cache_cursor_layout(out: *mut [usize; CURSOR_LAYOUT_LEN]);
}

/// The length of [`oracle_mp_cache_cursor_layout`]'s array.
pub const CURSOR_LAYOUT_LEN: usize = 31;
