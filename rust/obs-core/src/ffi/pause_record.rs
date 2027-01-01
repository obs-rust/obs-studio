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
    pub unsafe fn of_encoder(_encoder: NonNull<c_void>) -> Self {
        todo!()
    }

    /// The record of an output.
    ///
    /// # Safety
    /// As [`PausePtr::of_encoder`].
    #[must_use]
    pub unsafe fn of_output(_output: NonNull<c_void>) -> Self {
        todo!()
    }
}

impl PauseRecord {
    /// Takes the record's mutex until the value is dropped.
    ///
    /// # Safety
    /// The record outlives the value, and this thread does not hold its mutex.
    #[must_use]
    pub unsafe fn lock(record: PausePtr) -> Self {
        todo!("{record:?}")
    }

    /// The time of the last video frame.
    #[must_use]
    pub fn last_video_ts(&self) -> u64 {
        todo!("{:?}", self.record)
    }

    /// Stores the time of the last video frame.
    pub fn set_last_video_ts(&mut self, _ts: u64) {
        todo!()
    }

    /// When the pause starts, 0 for no pause.
    #[must_use]
    pub fn start(&self) -> u64 {
        todo!()
    }

    /// Stores when the pause starts.
    pub fn set_start(&mut self, _ts: u64) {
        todo!()
    }

    /// When the pause ends, 0 while that is not known.
    #[must_use]
    pub fn end(&self) -> u64 {
        todo!()
    }

    /// Stores when the pause ends.
    pub fn set_end(&mut self, _ts: u64) {
        todo!()
    }

    /// How much time the pauses took so far.
    #[must_use]
    pub fn offset(&self) -> u64 {
        todo!()
    }

    /// Stores how much time the pauses took.
    pub fn set_offset(&mut self, _ts: u64) {
        todo!()
    }
}
