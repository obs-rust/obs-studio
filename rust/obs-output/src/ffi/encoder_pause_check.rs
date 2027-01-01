//! `pause_reset()`, `video_pause_check()` and `audio_pause_check()` over
//! C-owned state: the pause record, through its owner
//! ([`obs_core::ffi::pause_record`], #7706), and the audio buffer's frames,
//! timestamp and planes, behind the private adapters of
//! `libobs/obs-encoder-pause-check-fields.c.h`.
//!
//! Declared in `obs-internal.h` without `EXPORT`, so the shims stay hidden
//! (`rust-hidden.d/obs-output-encoder_pause_check.txt`). The lock, every
//! read and write and the conversions are the safe core's
//! ([`crate::encoder_pause_check`]).
use core::ffi::c_void;
use core::ptr::NonNull;

use crate::encoder_pause_check::{self as check, Buffer, Record};
use obs_core::ffi::pause_record::{PausePtr, PauseRecord};

unsafe extern "C" {
    fn obs_encoder_pause_check_frames(data: *const c_void) -> u32;
    fn obs_encoder_pause_check_set_frames(data: *mut c_void, frames: u32);
    fn obs_encoder_pause_check_timestamp(data: *const c_void) -> u64;
    fn obs_encoder_pause_check_set_timestamp(data: *mut c_void, ts: u64);
    fn obs_encoder_pause_check_has_plane(data: *const c_void, plane: usize) -> bool;
    fn obs_encoder_pause_check_advance_plane(data: *mut c_void, plane: usize, bytes: u64);
}

/// A live pause record, never NULL (the C precondition). Its times are read and
/// written only between `lock` and `unlock`, through the value `lock` keeps.
struct Pause {
    record: PausePtr,
    held: Option<PauseRecord>,
}

impl Pause {
    /// # Safety
    /// `pause` is a live pause record, not NULL, with its mutex initialized and
    /// not held by this thread, until the value is gone.
    unsafe fn new(pause: *mut c_void) -> Self {
        Self {
            // SAFETY: the caller's.
            record: unsafe { PausePtr::new(NonNull::new_unchecked(pause)) },
            held: None,
        }
    }
}

impl Record for Pause {
    fn lock(&mut self) {
        // SAFETY: the live record of `new`; the core locks once.
        self.held = Some(unsafe { PauseRecord::lock(self.record) });
    }
    fn unlock(&mut self) {
        self.held = None;
    }
    fn set_last_video_ts(&mut self, ts: u64) {
        if let Some(held) = self.held.as_mut() {
            held.set_last_video_ts(ts);
        }
    }
    fn ts_start(&mut self) -> u64 {
        self.held.as_ref().map_or(0, PauseRecord::start)
    }
    fn set_ts_start(&mut self, ts: u64) {
        if let Some(held) = self.held.as_mut() {
            held.set_start(ts);
        }
    }
    fn ts_end(&mut self) -> u64 {
        self.held.as_ref().map_or(0, PauseRecord::end)
    }
    fn set_ts_end(&mut self, ts: u64) {
        if let Some(held) = self.held.as_mut() {
            held.set_end(ts);
        }
    }
    fn ts_offset(&mut self) -> u64 {
        self.held.as_ref().map_or(0, PauseRecord::offset)
    }
    fn set_ts_offset(&mut self, ts: u64) {
        if let Some(held) = self.held.as_mut() {
            held.set_offset(ts);
        }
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
    // SAFETY: the caller's live record.
    check::reset(&mut unsafe { Pause::new(pause) });
}

/// `bool video_pause_check(struct pause_data *pause, uint64_t timestamp)`.
///
/// # Safety
/// As for [`pause_reset`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn video_pause_check(pause: *mut c_void, timestamp: u64) -> bool {
    // SAFETY: the caller's live record.
    check::video_check(&mut unsafe { Pause::new(pause) }, timestamp)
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
    // SAFETY: the caller's live record.
    check::audio_check(
        &mut unsafe { Pause::new(pause) },
        &mut Audio(data),
        sample_rate,
        sample_bytes,
    )
}
