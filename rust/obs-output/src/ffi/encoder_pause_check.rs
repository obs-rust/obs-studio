//! `pause_reset()`, `video_pause_check()` and `audio_pause_check()` over
//! C-owned state: the pause record's mutex and four times, and the audio
//! buffer's frames, timestamp and planes, behind the private adapters of
//! `libobs/obs-encoder-pause-check-fields.c.h`.
//!
//! Declared in `obs-internal.h` without `EXPORT`, so the shims stay hidden
//! (`rust-hidden.d/obs-output-encoder_pause_check.txt`). The lock, every
//! read and write and the conversions are the safe core's
//! ([`crate::encoder_pause_check`]); Rust never sees `struct pause_data`,
//! `struct audio_data` or the pthread mutex.
use core::ffi::c_void;

use crate::encoder_pause_check::{self as check, Buffer, Record};

unsafe extern "C" {
    fn obs_encoder_pause_check_lock(pause: *mut c_void);
    fn obs_encoder_pause_check_unlock(pause: *mut c_void);
    fn obs_encoder_pause_check_set_last_video_ts(pause: *mut c_void, ts: u64);
    fn obs_encoder_pause_check_ts_start(pause: *const c_void) -> u64;
    fn obs_encoder_pause_check_set_ts_start(pause: *mut c_void, ts: u64);
    fn obs_encoder_pause_check_ts_end(pause: *const c_void) -> u64;
    fn obs_encoder_pause_check_set_ts_end(pause: *mut c_void, ts: u64);
    fn obs_encoder_pause_check_ts_offset(pause: *const c_void) -> u64;
    fn obs_encoder_pause_check_set_ts_offset(pause: *mut c_void, ts: u64);
    fn obs_encoder_pause_check_frames(data: *const c_void) -> u32;
    fn obs_encoder_pause_check_set_frames(data: *mut c_void, frames: u32);
    fn obs_encoder_pause_check_timestamp(data: *const c_void) -> u64;
    fn obs_encoder_pause_check_set_timestamp(data: *mut c_void, ts: u64);
    fn obs_encoder_pause_check_has_plane(data: *const c_void, plane: usize) -> bool;
    fn obs_encoder_pause_check_advance_plane(data: *mut c_void, plane: usize, bytes: u64);
}

/// A live pause record, never NULL (the C precondition, which this keeps:
/// the pointer goes to the adapters unchecked, as the original dereferences
/// it). Its fields are read and written only between `lock` and `unlock`.
struct Pause(*mut c_void);

impl Record for Pause {
    fn lock(&mut self) {
        // SAFETY: the caller's live record, its mutex initialized and not
        // held by this thread; the core locks once and unlocks once.
        unsafe { obs_encoder_pause_check_lock(self.0) }
    }
    fn unlock(&mut self) {
        // SAFETY: called once, after `lock`.
        unsafe { obs_encoder_pause_check_unlock(self.0) }
    }
    fn set_last_video_ts(&mut self, ts: u64) {
        // SAFETY: the live record, under its mutex.
        unsafe { obs_encoder_pause_check_set_last_video_ts(self.0, ts) }
    }
    fn ts_start(&mut self) -> u64 {
        // SAFETY: as for `set_last_video_ts`.
        unsafe { obs_encoder_pause_check_ts_start(self.0) }
    }
    fn set_ts_start(&mut self, ts: u64) {
        // SAFETY: as for `set_last_video_ts`.
        unsafe { obs_encoder_pause_check_set_ts_start(self.0, ts) }
    }
    fn ts_end(&mut self) -> u64 {
        // SAFETY: as for `set_last_video_ts`.
        unsafe { obs_encoder_pause_check_ts_end(self.0) }
    }
    fn set_ts_end(&mut self, ts: u64) {
        // SAFETY: as for `set_last_video_ts`.
        unsafe { obs_encoder_pause_check_set_ts_end(self.0, ts) }
    }
    fn ts_offset(&mut self) -> u64 {
        // SAFETY: as for `set_last_video_ts`.
        unsafe { obs_encoder_pause_check_ts_offset(self.0) }
    }
    fn set_ts_offset(&mut self, ts: u64) {
        // SAFETY: as for `set_last_video_ts`.
        unsafe { obs_encoder_pause_check_set_ts_offset(self.0, ts) }
    }
}

/// The caller's audio buffer, never NULL, lent for the call.
struct Audio(*mut c_void);

impl Buffer for Audio {
    fn frames(&mut self) -> u32 {
        // SAFETY: the caller's live buffer, lent exclusively for the call.
        unsafe { obs_encoder_pause_check_frames(self.0) }
    }
    fn set_frames(&mut self, frames: u32) {
        // SAFETY: as for `frames`.
        unsafe { obs_encoder_pause_check_set_frames(self.0, frames) }
    }
    fn timestamp(&mut self) -> u64 {
        // SAFETY: as for `frames`.
        unsafe { obs_encoder_pause_check_timestamp(self.0) }
    }
    fn set_timestamp(&mut self, ts: u64) {
        // SAFETY: as for `frames`.
        unsafe { obs_encoder_pause_check_set_timestamp(self.0, ts) }
    }
    fn has_plane(&mut self, plane: usize) -> bool {
        // SAFETY: as for `frames`; the core asks only planes below
        // MAX_AV_PLANES.
        unsafe { obs_encoder_pause_check_has_plane(self.0, plane) }
    }
    fn advance_plane(&mut self, plane: usize, bytes: u64) {
        // SAFETY: as for `has_plane`, for a plane the core found set; the
        // pointer moves as the original moved it.
        unsafe { obs_encoder_pause_check_advance_plane(self.0, plane, bytes) }
    }
}

/// `void pause_reset(struct pause_data *pause)`.
///
/// # Safety
/// As for the C function: `pause` is a live pause record, not NULL, with its
/// mutex initialized and not held by this thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pause_reset(pause: *mut c_void) {
    check::reset(&mut Pause(pause));
}

/// `bool video_pause_check(struct pause_data *pause, uint64_t timestamp)`.
///
/// # Safety
/// As for [`pause_reset`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn video_pause_check(pause: *mut c_void, timestamp: u64) -> bool {
    check::video_check(&mut Pause(pause), timestamp)
}

/// `bool audio_pause_check(struct pause_data *pause, struct audio_data
/// *data, size_t sample_rate, size_t sample_bytes)`.
///
/// # Safety
/// As for [`pause_reset`], and `data` is a live audio buffer, not NULL,
/// whose set planes may move `cut * sample_bytes` bytes on. A
/// `sample_rate` of 0 with a pause on aborts, as the C traps on it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn audio_pause_check(
    pause: *mut c_void,
    data: *mut c_void,
    sample_rate: usize,
    sample_bytes: usize,
) -> bool {
    check::audio_check(
        &mut Pause(pause),
        &mut Audio(data),
        sample_rate,
        sample_bytes,
    )
}
