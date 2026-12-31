//! The owner of an encoder's pairing and start times (#7706). A video encoder
//! and the audio encoders of the same output wait for each other, so that sound
//! and picture start together.
//!
//! The fields stay in `struct obs_encoder`, with no copy here: the unchanged C
//! tests read and write them ("C-stored" in the ownership rules of
//! `docs/rust-port/testing-policy.md`).
//!
//! Who may touch what:
//!
//! - The list of paired encoders changes only under the encoder's `init_mutex`
//!   while it has no connection. Its media thread reads it while it is connected,
//!   so the two never meet.
//! - The two start times are written by the encoder's media thread, and by the
//!   shutdown. A paired encoder reads them on a thread of its own, at any time.
//!   Each has a flag that says that it has its value, stored after it.
//!
//! [`EncoderTiming`] is the encoder's own side. [`PairedTiming`] is what a paired
//! encoder sees: a start time only once its flag is set.
//!
//! Intentional difference: the start times are loaded and stored atomically. In
//! the C, an encoder that starts again writes `first_raw_ts` while a paired one
//! can still be reading it (as `start_ts`, #7094). The values are the same.

use core::ffi::c_void;
use core::marker::PhantomData;
use core::ptr::NonNull;

/// An encoder's pairing and start times, for the thread that owns them.
#[derive(Debug)]
pub struct EncoderTiming {
    encoder: NonNull<c_void>,
    /// The value belongs to one thread: neither `Send` nor `Sync`.
    thread: PhantomData<*mut ()>,
}

/// The start times of an encoder that this one is paired with.
#[derive(Debug)]
pub struct PairedTiming {
    encoder: NonNull<c_void>,
}

impl EncoderTiming {
    /// # Safety
    /// `encoder` is live and outlives the value. This thread is its media thread
    /// while it is connected, or holds its `init_mutex` while it is not.
    #[must_use]
    pub unsafe fn of(_encoder: NonNull<c_void>) -> Self {
        todo!()
    }

    /// Whether the encoder got its first frame.
    #[must_use]
    pub fn first_received(&self) -> bool {
        todo!()
    }

    /// Says that the encoder got its first frame. Paired encoders read
    /// [`EncoderTiming::first_raw_ts`] from now on.
    pub fn mark_first_received(&self) {
        todo!()
    }

    /// The time of the first frame.
    #[must_use]
    pub fn first_raw_ts(&self) -> u64 {
        todo!()
    }

    /// Stores the time of the first frame, before
    /// [`EncoderTiming::mark_first_received`].
    pub fn set_first_raw_ts(&self, _timestamp: u64) {
        todo!()
    }

    /// The time of the first encoded frame, 0 for none yet.
    #[must_use]
    pub fn start_ts(&self) -> u64 {
        todo!()
    }

    /// Stores the time of the first encoded frame.
    pub fn set_start_ts(&self, _timestamp: u64) {
        todo!()
    }

    /// Says that [`EncoderTiming::start_ts`] has its value. Paired encoders read
    /// it from now on.
    pub fn mark_start_ts_set(&self) {
        todo!()
    }

    /// Forgets both start times, as a shutdown does: first the flags, then
    /// `start_ts`. `first_raw_ts` keeps its old value, which no flag announces.
    pub fn reset(&self) {
        todo!()
    }

    /// `paired_encoders.num`.
    #[must_use]
    pub fn paired_count(&self) -> usize {
        todo!()
    }

    /// The weak reference at `index`, which the list keeps; `None` past the end.
    #[must_use]
    pub fn paired(&self, _index: usize) -> Option<NonNull<c_void>> {
        todo!()
    }

    /// Adds a weak reference, which the list now has.
    ///
    /// # Safety
    /// `weak` is a weak reference of the caller. This thread holds the encoder's
    /// `init_mutex`, and the encoder has no connection.
    pub unsafe fn push_paired(&self, _weak: NonNull<c_void>) {
        todo!()
    }

    /// Frees the list, whose references are gone.
    ///
    /// # Safety
    /// As [`EncoderTiming::push_paired`].
    pub unsafe fn free_paired(&self) {
        todo!()
    }
}

impl PairedTiming {
    /// # Safety
    /// `encoder` is live and outlives the value, as with a strong reference.
    #[must_use]
    pub unsafe fn of(_encoder: NonNull<c_void>) -> Self {
        todo!()
    }

    /// The time of the first frame, `None` before the encoder got one.
    #[must_use]
    pub fn first_raw_ts(&self) -> Option<u64> {
        todo!()
    }

    /// The time of the first encoded frame, `None` before there is one.
    #[must_use]
    pub fn start_ts(&self) -> Option<u64> {
        todo!()
    }
}
