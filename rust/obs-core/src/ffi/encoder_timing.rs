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
use core::sync::atomic::Ordering::{Acquire, Relaxed, Release, SeqCst};
use core::sync::atomic::{AtomicBool, AtomicU64};

use obs_util::ffi::darray::{darray, darray_free, darray_push_back};

/// `struct obs_encoder_timing`: where the fields of an encoder are.
#[repr(C)]
struct Fields {
    first_received: *mut bool,
    first_raw_ts: *mut u64,
    start_ts_set: *mut bool,
    start_ts: *mut u64,
    paired_encoders: *mut darray,
}

unsafe extern "C" {
    fn obs_encoder_timing_of(encoder: *mut c_void) -> Fields;
}

/// The fields of the live encoder of an [`EncoderTiming`] or [`PairedTiming`].
#[inline]
fn fields(encoder: NonNull<c_void>) -> Fields {
    // SAFETY: both types keep a live encoder.
    unsafe { obs_encoder_timing_of(encoder.as_ptr()) }
}

// SAFETY (every method): an aligned field of a live encoder. All that Rust does
// with these four goes through here, atomically, and C uses os_atomic calls for
// the flags. The C GPU encode loop still reads and writes the start times as
// plain values, on the encoder's media thread.
impl Fields {
    #[inline]
    fn first_received(&self) -> &AtomicBool {
        // SAFETY: see the impl.
        unsafe { AtomicBool::from_ptr(self.first_received) }
    }
    #[inline]
    fn first_raw_ts(&self) -> &AtomicU64 {
        // SAFETY: see the impl.
        unsafe { AtomicU64::from_ptr(self.first_raw_ts) }
    }
    #[inline]
    fn start_ts_set(&self) -> &AtomicBool {
        // SAFETY: see the impl.
        unsafe { AtomicBool::from_ptr(self.start_ts_set) }
    }
    #[inline]
    fn start_ts(&self) -> &AtomicU64 {
        // SAFETY: see the impl.
        unsafe { AtomicU64::from_ptr(self.start_ts) }
    }
}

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
    #[inline]
    fn fields(&self) -> Fields {
        fields(self.encoder)
    }

    /// # Safety
    /// `encoder` is live and outlives the value. This thread is its media thread
    /// while it is connected, or holds its `init_mutex` while it is not. An audio
    /// encoder with a worker has two: the audio thread stores the first frame's
    /// time before it hands the worker its first packet, and only reads
    /// [`EncoderTiming::first_received`] after that.
    #[must_use]
    pub unsafe fn of(encoder: NonNull<c_void>) -> Self {
        Self {
            encoder,
            thread: PhantomData,
        }
    }

    /// Whether the encoder got its first frame.
    #[must_use]
    pub fn first_received(&self) -> bool {
        self.fields().first_received().load(SeqCst)
    }

    /// Says that the encoder got its first frame. Paired encoders read
    /// [`EncoderTiming::first_raw_ts`] from now on.
    pub fn mark_first_received(&self) {
        self.fields().first_received().store(true, SeqCst);
    }

    /// The time of the first frame.
    #[must_use]
    pub fn first_raw_ts(&self) -> u64 {
        self.fields().first_raw_ts().load(Relaxed)
    }

    /// Stores the time of the first frame, before
    /// [`EncoderTiming::mark_first_received`].
    pub fn set_first_raw_ts(&self, timestamp: u64) {
        self.fields().first_raw_ts().store(timestamp, Relaxed);
    }

    /// The time of the first encoded frame, 0 for none yet.
    #[must_use]
    pub fn start_ts(&self) -> u64 {
        self.fields().start_ts().load(Relaxed)
    }

    /// Stores the time of the first encoded frame.
    pub fn set_start_ts(&self, timestamp: u64) {
        self.fields().start_ts().store(timestamp, Relaxed);
    }

    /// Says that [`EncoderTiming::start_ts`] has its value. Paired encoders read
    /// it from now on.
    pub fn mark_start_ts_set(&self) {
        self.fields().start_ts_set().store(true, SeqCst);
    }

    /// Forgets both start times, as a shutdown does: first the flags, then
    /// `start_ts`. `first_raw_ts` keeps its old value, which no flag announces.
    pub fn reset(&self) {
        let fields = self.fields();
        fields.first_received().store(false, SeqCst);
        fields.start_ts_set().store(false, SeqCst);
        fields.start_ts().store(0, Release);
    }

    /// `paired_encoders.num`.
    #[must_use]
    pub fn paired_count(&self) -> usize {
        // SAFETY: the list of the live encoder, which nobody changes meanwhile.
        unsafe { (*self.fields().paired_encoders).num }
    }

    /// The weak reference at `index`, which the list keeps; `None` past the end.
    #[must_use]
    pub fn paired(&self, index: usize) -> Option<NonNull<c_void>> {
        if index >= self.paired_count() {
            return None;
        }
        // SAFETY: as in `paired_count`; there is such an entry.
        NonNull::new(unsafe {
            *(*self.fields().paired_encoders)
                .array
                .cast::<*mut c_void>()
                .add(index)
        })
    }

    /// Adds a weak reference, which the list now has.
    ///
    /// # Safety
    /// `weak` is a weak reference of the caller. This thread holds the encoder's
    /// `init_mutex`, and the encoder has no connection.
    pub unsafe fn push_paired(&self, weak: NonNull<c_void>) {
        let weak = weak.as_ptr();
        // SAFETY: the caller has the list to itself; the pointer is copied.
        unsafe {
            darray_push_back(
                size_of::<*mut c_void>(),
                self.fields().paired_encoders,
                (&raw const weak).cast(),
            );
        }
    }

    /// Frees the list, whose references are gone.
    ///
    /// # Safety
    /// As [`EncoderTiming::push_paired`].
    pub unsafe fn free_paired(&self) {
        // SAFETY: the caller has the list to itself.
        unsafe { darray_free(self.fields().paired_encoders) };
    }
}

// SAFETY: it only loads atomics of an encoder that outlives it.
unsafe impl Send for PairedTiming {}

impl PairedTiming {
    /// # Safety
    /// `encoder` is live and outlives the value, as with a strong reference.
    #[must_use]
    pub unsafe fn of(encoder: NonNull<c_void>) -> Self {
        Self { encoder }
    }

    /// The time of the first frame, `None` before the encoder got one.
    #[must_use]
    pub fn first_raw_ts(&self) -> Option<u64> {
        let fields = fields(self.encoder);
        let received = fields.first_received().load(SeqCst);
        received.then(|| fields.first_raw_ts().load(Relaxed))
    }

    /// The time of the first encoded frame, `None` before there is one.
    #[must_use]
    pub fn start_ts(&self) -> Option<u64> {
        let fields = fields(self.encoder);
        read_announced(
            || fields.start_ts_set().load(SeqCst),
            || fields.start_ts().load(Acquire),
        )
    }
}

/// A time that `flag` announces, `None` for none. The flag has to be set before
/// and after the read: a shutdown in between clears the flag and then the time,
/// and a time from before it is no use to whoever waits for the next start
/// (#7094). 0 is no time.
#[inline]
pub fn read_announced(mut flag: impl FnMut() -> bool, value: impl FnOnce() -> u64) -> Option<u64> {
    if !flag() {
        return None;
    }
    let value = value();
    (flag() && value != 0).then_some(value)
}
