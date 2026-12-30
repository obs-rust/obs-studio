//! The functions of `media-playback/cursor.h`, which `cache.c.h` calls in
//! the hybrid build; see [`crate::cursor`].
//!
//! # Safety
//!
//! Every function takes a pointer to the `struct mp_cache_cursor` of a live
//! `struct mp_cache`, valid for the call and written by no other thread
//! during it: the cache's thread is its only writer, and holds the cache's
//! mutex around each call that changes a next timestamp, which the status
//! getters read. `f` points to a `struct mp_cache_frames` whose
//! `v_timestamps` plus `i * v_stride` bytes is an aligned, readable `u64` for
//! each `i` below `v_count` (the timestamp fields of the cached video
//! frames), the same for audio. `mp_cache_cursor_video_sent()` and
//! `_audio_sent()` are called only after `MP_CACHE_SEND_FRAME`, so the frame
//! they move past exists.

use crate::cursor::{Cursor, Frames, Next, Stream};

/// `struct mp_cache_frames`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MpCacheFrames {
    pub has_video: bool,
    pub v_timestamps: *const u64,
    pub v_stride: usize,
    pub v_count: usize,
    pub has_audio: bool,
    pub a_timestamps: *const u64,
    pub a_stride: usize,
    pub a_count: usize,
}

/// Reads the timestamp of frame `i` of one stream.
///
/// # Safety
///
/// `i` is below the stream's count; the module's contract covers the read.
unsafe fn read_ts(timestamps: *const u64, stride: usize, i: usize) -> u64 {
    // SAFETY: the caller's contract.
    unsafe { timestamps.byte_add(i * stride).read() }
}

/// Runs `body` on the frames at `f`.
///
/// # Safety
///
/// The module's contract for `f`.
unsafe fn frames<R>(f: *const MpCacheFrames, body: impl FnOnce(&Frames<'_>) -> R) -> R {
    // SAFETY: the module's contract.
    let f = unsafe { *f };
    let video = move |i: usize| {
        // SAFETY: the cursor reads only frames below v_count (module docs).
        unsafe { read_ts(f.v_timestamps, f.v_stride, i) }
    };
    let audio = move |i: usize| {
        // SAFETY: as above, for the audio segments.
        unsafe { read_ts(f.a_timestamps, f.a_stride, i) }
    };
    body(&Frames {
        video: Stream {
            present: f.has_video,
            count: f.v_count,
            timestamp: &video,
        },
        audio: Stream {
            present: f.has_audio,
            count: f.a_count,
            timestamp: &audio,
        },
    })
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_cache_cursor_seek(
    cur: *mut Cursor,
    f: *const MpCacheFrames,
    pos: i64,
    media_duration: i64,
    speed: core::ffi::c_int,
) -> bool {
    // SAFETY: the module's contract.
    unsafe { frames(f, |f| (*cur).seek(f, pos, media_duration, speed)) }
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_cache_cursor_next_video(
    cur: *mut Cursor,
    f: *const MpCacheFrames,
    preload: bool,
    has_seek_cb: bool,
    request_preload: bool,
    base_sys_ts: i64,
) -> Next {
    // SAFETY: the module's contract.
    unsafe {
        frames(f, |f| {
            (*cur).next_video(f, preload, has_seek_cb, request_preload, base_sys_ts)
        })
    }
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_cache_cursor_video_sent(cur: *mut Cursor, f: *const MpCacheFrames) {
    // SAFETY: the module's contract.
    unsafe { frames(f, |f| (*cur).video_sent(f)) }
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_cache_cursor_next_audio(
    cur: *mut Cursor,
    f: *const MpCacheFrames,
    base_sys_ts: i64,
) -> Next {
    // SAFETY: the module's contract.
    unsafe { frames(f, |f| (*cur).next_audio(f, base_sys_ts)) }
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_cache_cursor_audio_sent(cur: *mut Cursor, f: *const MpCacheFrames) {
    // SAFETY: the module's contract.
    unsafe { frames(f, |f| (*cur).audio_sent(f)) }
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_cache_cursor_reset_ts(
    cur: *mut Cursor,
    f: *const MpCacheFrames,
    now: u64,
) {
    // SAFETY: the module's contract.
    unsafe { frames(f, |f| (*cur).reset_ts(f, now)) }
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_cache_cursor_begin_restart(
    cur: *mut Cursor,
    f: *const MpCacheFrames,
) -> i64 {
    // SAFETY: the module's contract.
    unsafe { frames(f, |f| (*cur).begin_restart(f)) }
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_cache_cursor_restart(
    cur: *mut Cursor,
    f: *const MpCacheFrames,
    active: bool,
    offset: i64,
    now: u64,
) {
    // SAFETY: the module's contract.
    unsafe { frames(f, |f| (*cur).restart(f, active, offset, now)) }
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_cache_cursor_advance(cur: *mut Cursor, f: *const MpCacheFrames) {
    // SAFETY: the module's contract.
    unsafe { frames(f, |f| (*cur).advance(f)) }
}

/// # Safety
///
/// See the [module](self). The cursor is only read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_cache_cursor_ended(
    cur: *const Cursor,
    f: *const MpCacheFrames,
) -> bool {
    // SAFETY: the module's contract.
    unsafe { frames(f, |f| (*cur).ended(f)) }
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_cache_cursor_reach_end(
    cur: *mut Cursor,
    f: *const MpCacheFrames,
) -> bool {
    // SAFETY: the module's contract.
    unsafe { frames(f, |f| (*cur).reach_end(f)) }
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_cache_cursor_hold(cur: *mut Cursor, frame_interval_ns: u64) {
    // SAFETY: the module's contract.
    unsafe { &mut *cur }.hold(frame_interval_ns);
}
