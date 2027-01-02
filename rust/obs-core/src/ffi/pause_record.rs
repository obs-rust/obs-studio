//! The owner of a pause record (#7706): when a pause starts and ends, how much
//! time the pauses took, and the last video frame. Every encoder has one, and
//! so does every output.
//!
//! The record stays in `struct obs_encoder` and `struct obs_output`, with no copy
//! here: the unchanged C tests read and write it ("C-stored" in the ownership
//! rules of `docs/rust-port/testing-policy.md`).
//!
//! [`PauseRecord`] is the way to the times. [`PauseRecord::lock`] takes the
//! record's own mutex and dropping the value unlocks it. The mutex is not
//! recursive. The media threads and the thread that pauses an output meet here.
//!
//! No intentional differences from C.

use core::ffi::c_void;
use core::marker::PhantomData;
use core::ptr::NonNull;

/// `struct obs_pause_times`: where the times of a record are.
#[repr(C)]
struct Times {
    last_video_ts: *mut u64,
    ts_start: *mut u64,
    ts_end: *mut u64,
    ts_offset: *mut u64,
}

unsafe extern "C" {
    fn obs_pause_record_of_encoder(encoder: *mut c_void) -> *mut c_void;
    fn obs_pause_record_of_output(output: *mut c_void) -> *mut c_void;
    fn obs_pause_record_times(pause: *mut c_void) -> Times;
    // C locks its own mutex: on Windows, Rust can link another pthread library.
    fn obs_pause_record_lock(pause: *mut c_void);
    fn obs_pause_record_unlock(pause: *mut c_void);
}

/// A `struct pause_data` of a live encoder or output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PausePtr(NonNull<c_void>);

/// The times of a pause record, for as long as this thread holds its mutex.
#[derive(Debug)]
pub struct PauseRecord {
    record: PausePtr,
    /// The thread that locks the mutex unlocks it: neither `Send` nor `Sync`.
    thread: PhantomData<*mut ()>,
}

impl PausePtr {
    /// # Safety
    /// `record` is a live `struct pause_data` with an initialized mutex.
    #[must_use]
    pub unsafe fn new(record: NonNull<c_void>) -> Self {
        Self(record)
    }

    /// The record of an encoder.
    ///
    /// # Safety
    /// `encoder` is live, and its mutexes are initialized.
    #[must_use]
    pub unsafe fn of_encoder(encoder: NonNull<c_void>) -> Self {
        // SAFETY: a live encoder; the record is a field of it, never NULL.
        Self(unsafe { NonNull::new_unchecked(obs_pause_record_of_encoder(encoder.as_ptr())) })
    }

    /// The record of an output.
    ///
    /// # Safety
    /// As [`PausePtr::of_encoder`].
    #[must_use]
    pub unsafe fn of_output(output: NonNull<c_void>) -> Self {
        // SAFETY: a live output; the record is a field of it, never NULL.
        Self(unsafe { NonNull::new_unchecked(obs_pause_record_of_output(output.as_ptr())) })
    }
}

impl Drop for PauseRecord {
    #[inline]
    fn drop(&mut self) {
        // SAFETY: a live record whose mutex this thread holds.
        unsafe { obs_pause_record_unlock(self.record.0.as_ptr()) };
    }
}

// SAFETY (every method): the times of the live record, which this thread has to
// itself until the value is dropped.
impl PauseRecord {
    /// Takes the record's mutex until the value is dropped.
    ///
    /// # Safety
    /// The record outlives the value, and this thread does not hold its mutex.
    #[must_use]
    pub unsafe fn lock(record: PausePtr) -> Self {
        // SAFETY: a live record whose mutex this thread does not hold.
        unsafe { obs_pause_record_lock(record.0.as_ptr()) };
        Self {
            record,
            thread: PhantomData,
        }
    }

    /// The record that is locked.
    #[must_use]
    pub fn record(&self) -> PausePtr {
        self.record
    }

    #[inline]
    fn times(&self) -> Times {
        // SAFETY: a live record.
        unsafe { obs_pause_record_times(self.record.0.as_ptr()) }
    }

    /// The time of the last video frame.
    #[must_use]
    pub fn last_video_ts(&self) -> u64 {
        // SAFETY: see the impl.
        unsafe { *self.times().last_video_ts }
    }

    /// Stores the time of the last video frame.
    pub fn set_last_video_ts(&mut self, ts: u64) {
        // SAFETY: see the impl.
        unsafe { *self.times().last_video_ts = ts };
    }

    /// When the pause starts, 0 for no pause.
    #[must_use]
    pub fn start(&self) -> u64 {
        // SAFETY: see the impl.
        unsafe { *self.times().ts_start }
    }

    /// Stores when the pause starts.
    pub fn set_start(&mut self, ts: u64) {
        // SAFETY: see the impl.
        unsafe { *self.times().ts_start = ts };
    }

    /// When the pause ends, 0 while that is not known.
    #[must_use]
    pub fn end(&self) -> u64 {
        // SAFETY: see the impl.
        unsafe { *self.times().ts_end }
    }

    /// Stores when the pause ends.
    pub fn set_end(&mut self, ts: u64) {
        // SAFETY: see the impl.
        unsafe { *self.times().ts_end = ts };
    }

    /// How much time the pauses took so far.
    #[must_use]
    pub fn offset(&self) -> u64 {
        // SAFETY: see the impl.
        unsafe { *self.times().ts_offset }
    }

    /// Stores how much time the pauses took.
    pub fn set_offset(&mut self, ts: u64) {
        // SAFETY: see the impl.
        unsafe { *self.times().ts_offset = ts };
    }
}
