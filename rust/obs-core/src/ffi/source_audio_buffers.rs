//! The owner of a source's audio input buffers and their timing (#7708): the
//! queue of each channel (`audio_input_buf`), the time of its first sample
//! (`audio_ts`) and the fields that say where the next packet goes.
//!
//! The fields stay in `struct obs_source`, in their C layout and with no copy
//! here: the unchanged C tests write them on live sources ("C-stored" in the
//! ownership rules of `docs/rust-port/testing-policy.md`).
//!
//! [`AudioBuffers`] is the way to the fields. [`AudioBuffers::lock`] takes the
//! source's own `audio_buf_mutex` and dropping the value unlocks it;
//! [`AudioBuffers::held`] is for a function whose C caller holds the mutex
//! already.
//!
//! `audio_buf_mutex` is not recursive and is the innermost lock: while a value
//! lives, its thread locks nothing else and calls no callback, signal or log
//! handler. No method here does.
//!
//! ThreadSanitizer builds instrument only the C, so they see the mutex but not
//! the reads and writes made here. The guard and
//! `ci/test_audio_buffers_field_access.py` are what keep them under the lock.
//!
//! No intentional differences from C.

use core::ffi::c_void;
use core::marker::PhantomData;
use core::mem::ManuallyDrop;
use core::ptr::NonNull;
use core::sync::atomic::{AtomicBool, Ordering};

use super::audio_discard::obs_audio_input;
use obs_util::ffi::deque::{deque, deque_place, deque_pop_back, deque_pop_front, deque_push_back};

/// `MAX_AUDIO_CHANNELS`: the length of `audio_input_buf`.
pub const MAX_CHANNELS: usize = 8;

/// `struct obs_source_audio_buffers_offsets` (`obs-internal.h`): the offset of
/// each field in `struct obs_source`.
#[repr(C)]
struct Offsets {
    input: usize,
    last_input_size: usize,
    audio_ts: usize,
    timing_set: usize,
    timing_adjust: usize,
    next_audio_sys_ts_min: usize,
    resample_offset: usize,
    sync_offset: usize,
    last_sync_offset: usize,
    last_output_frame_ts: usize,
    own_clock_timing_adjust: usize,
    own_clock_timing_set: usize,
    own_clock_compensation: usize,
    own_clock_drift: usize,
    pending: usize,
    pending_stop: usize,
}

unsafe extern "C" {
    #[link_name = "obs_source_audio_buffers_offsets"]
    safe static OFFSETS: Offsets;
    // C locks its own mutex: on Windows, Rust can link another pthread library.
    fn obs_source_audio_buffers_lock(source: *mut c_void);
    fn obs_source_audio_buffers_unlock(source: *mut c_void);
}

/// A source's audio input buffers, for as long as this thread holds
/// `audio_buf_mutex`.
#[derive(Debug)]
pub struct AudioBuffers {
    source: NonNull<c_void>,
    /// The thread that locks the mutex unlocks it: neither `Send` nor `Sync`.
    thread: PhantomData<*mut ()>,
}

impl Drop for AudioBuffers {
    #[inline]
    fn drop(&mut self) {
        // SAFETY: a live source whose mutex `lock` took on this thread. `held`
        // hands out no value that is dropped.
        unsafe { obs_source_audio_buffers_unlock(self.source.as_ptr()) };
    }
}

macro_rules! field {
    ($(#[$doc:meta])* $get:ident, $set:ident, $type:ty) => {
        $(#[$doc])*
        #[inline]
        pub fn $get(&self) -> $type {
            // SAFETY: see the impl.
            unsafe { self.at::<$type>(OFFSETS.$get).read() }
        }
        /// Stores the field of the same name.
        #[inline]
        pub fn $set(&self, value: $type) {
            // SAFETY: see the impl.
            unsafe { self.at::<$type>(OFFSETS.$get).write(value) }
        }
    };
}

// SAFETY (every method): `at` gives the address of a field of the live source,
// and this thread has the fields to itself until the value is dropped (`lock`,
// `held`). Each method reads or writes through the raw address and
// keeps no reference.
impl AudioBuffers {
    /// Takes `audio_buf_mutex` until the value is dropped.
    ///
    /// # Safety
    /// `source` is a live source that outlives the value. This thread does not
    /// hold its `audio_buf_mutex`.
    #[inline]
    pub unsafe fn lock(source: NonNull<c_void>) -> Self {
        let buffers = Self {
            source,
            thread: PhantomData,
        };
        // SAFETY: a live source whose mutex this thread does not hold.
        unsafe { obs_source_audio_buffers_lock(source.as_ptr()) };
        buffers
    }

    /// The buffers of a source whose `audio_buf_mutex` is not this value's to
    /// unlock, so it is never dropped.
    ///
    /// # Safety
    /// `source` is a live source that outlives the value. This thread holds
    /// its `audio_buf_mutex` for as long as the value lives, or nothing else
    /// can reach the source.
    #[inline]
    pub const unsafe fn held(source: NonNull<c_void>) -> ManuallyDrop<Self> {
        ManuallyDrop::new(Self {
            source,
            thread: PhantomData,
        })
    }

    /// `os_atomic_load_bool(&own_clock_compensation)` without the mutex, for
    /// the input path, which reads the flag before it takes it.
    ///
    /// # Safety
    /// `source` is a live source.
    #[inline]
    pub unsafe fn own_clock_compensation_unlocked(source: NonNull<c_void>) -> bool {
        // SAFETY: C's `offsetof` of the flag in the live source; every side uses
        // the `os_atomic_*_bool()` calls on it.
        unsafe {
            let flag = source.as_ptr().byte_add(OFFSETS.own_clock_compensation);
            AtomicBool::from_ptr(flag.cast())
        }
        .load(Ordering::SeqCst)
    }

    /// The address of the field at `offset`, one of [`OFFSETS`].
    #[inline]
    fn at<T>(&self, offset: usize) -> *mut T {
        // SAFETY: C's `offsetof` of a field, so inside the live source.
        unsafe { self.source.as_ptr().byte_add(offset).cast() }
    }

    field!(
        /// `audio_ts`: the time of the first buffered sample, 0 for none.
        audio_ts,
        set_audio_ts,
        u64
    );
    field!(
        /// `next_audio_sys_ts_min`.
        next_audio_sys_ts_min,
        set_next_audio_sys_ts_min,
        u64
    );
    field!(
        /// `resample_offset`: what the resampler holds back, in nanoseconds.
        resample_offset,
        set_resample_offset,
        u64
    );
    field!(
        /// `sync_offset`, in nanoseconds.
        sync_offset,
        set_sync_offset,
        i64
    );
    field!(
        /// `last_output_frame_ts`: the timestamp of the source's last video
        /// frame, 0 for none.
        last_output_frame_ts,
        set_last_output_frame_ts,
        u64
    );
    field!(
        /// `last_sync_offset`.
        last_sync_offset,
        set_last_sync_offset,
        i64
    );
    field!(
        /// `own_clock_timing_adjust`.
        own_clock_timing_adjust,
        set_own_clock_timing_adjust,
        u64
    );
    field!(
        /// `own_clock_timing_set`.
        own_clock_timing_set,
        set_own_clock_timing_set,
        bool
    );

    /// `timing_set`, `volatile` in the C.
    #[inline]
    pub fn timing_set(&self) -> bool {
        // SAFETY: see the impl.
        unsafe { self.at::<bool>(OFFSETS.timing_set).read_volatile() }
    }
    /// Stores `timing_set`.
    #[inline]
    pub fn set_timing_set(&self, value: bool) {
        // SAFETY: see the impl.
        unsafe { self.at::<bool>(OFFSETS.timing_set).write_volatile(value) }
    }
    /// `timing_adjust`, `volatile` in the C.
    #[inline]
    pub fn timing_adjust(&self) -> u64 {
        // SAFETY: see the impl.
        unsafe { self.at::<u64>(OFFSETS.timing_adjust).read_volatile() }
    }
    /// Stores `timing_adjust`.
    #[inline]
    pub fn set_timing_adjust(&self, value: u64) {
        // SAFETY: see the impl.
        unsafe { self.at::<u64>(OFFSETS.timing_adjust).write_volatile(value) }
    }
    /// `last_audio_input_buf_size = 0`.
    #[inline]
    pub fn clear_last_input_size(&self) {
        // SAFETY: see the impl.
        unsafe { self.at::<usize>(OFFSETS.last_input_size).write(0) }
    }

    #[inline]
    fn compensation(&self) -> &AtomicBool {
        // SAFETY: see the impl; every side uses the `os_atomic_*_bool()` calls
        // on this field, which are sequentially consistent.
        unsafe { AtomicBool::from_ptr(self.at(OFFSETS.own_clock_compensation)) }
    }
    /// `os_atomic_load_bool(&own_clock_compensation)`.
    #[inline]
    pub fn own_clock_compensation(&self) -> bool {
        self.compensation().load(Ordering::SeqCst)
    }
    /// `os_atomic_set_bool(&own_clock_compensation, value)`.
    #[inline]
    pub fn set_own_clock_compensation(&self, value: bool) {
        self.compensation().store(value, Ordering::SeqCst);
    }
    /// The address of `own_clock_drift`, a `struct obs_source_own_clock_drift`
    /// that `obs-source` mirrors. Valid while the value lives.
    #[inline]
    pub fn own_clock_drift(&self) -> *mut c_void {
        self.at(OFFSETS.own_clock_drift)
    }

    #[inline]
    fn channel(&self, channel: usize) -> *mut deque {
        assert!(channel < MAX_CHANNELS, "audio channel {channel}");
        // SAFETY: an element of `audio_input_buf[MAX_AUDIO_CHANNELS]`.
        unsafe { self.at::<deque>(OFFSETS.input).add(channel) }
    }
    /// The address of `audio_input_buf[channel]`, for a C step that reads the
    /// buffer. Valid while the value lives.
    #[inline]
    pub fn input(&self, channel: usize) -> *mut deque {
        self.channel(channel)
    }
    /// Stub: both flags are `timing_set`. The fields the discard steps of the audio tick
    /// (`super::audio_discard`) read and change, by address. Valid while the
    /// value lives. `audio_pending` and `pending_stop` are the tick's and the
    /// render's, which hold this mutex too when they write them there.
    #[inline]
    pub fn discard_input(&self) -> obs_audio_input {
        obs_audio_input {
            buf: self.at(OFFSETS.input),
            audio_ts: self.at(OFFSETS.audio_ts),
            last_size: self.at(OFFSETS.last_input_size),
            pending: self.at(OFFSETS.timing_set),
            pending_stop: self.at(OFFSETS.timing_set),
            timing_set: self.at(OFFSETS.timing_set),
        }
    }
    /// `audio_input_buf[channel].size`, in bytes.
    #[inline]
    pub fn input_size(&self, channel: usize) -> usize {
        // SAFETY: see the impl.
        unsafe { (&raw const (*self.channel(channel)).size).read() }
    }
    /// `deque_pop_front(&audio_input_buf[channel], NULL, size)`.
    #[inline]
    pub fn pop_front(&self, channel: usize, size: usize) {
        // SAFETY: see the impl.
        unsafe { deque_pop_front(self.channel(channel), core::ptr::null_mut(), size) }
    }
    /// `deque_pop_back(&audio_input_buf[channel], NULL, size)`.
    #[inline]
    pub fn pop_back(&self, channel: usize, size: usize) {
        // SAFETY: see the impl.
        unsafe { deque_pop_back(self.channel(channel), core::ptr::null_mut(), size) }
    }
    /// `deque_place(&audio_input_buf[channel], placement, data, size)`.
    ///
    /// # Safety
    /// `data` has `size` readable bytes outside the buffers.
    #[inline]
    pub unsafe fn place(&self, channel: usize, placement: usize, data: *const c_void, size: usize) {
        // SAFETY: see the impl, and the caller's.
        unsafe { deque_place(self.channel(channel), placement, data, size) }
    }
    /// `deque_push_back(&audio_input_buf[channel], data, size)`.
    ///
    /// # Safety
    /// `data` has `size` readable bytes outside the buffers.
    #[inline]
    pub unsafe fn push_back(&self, channel: usize, data: *const c_void, size: usize) {
        // SAFETY: see the impl, and the caller's.
        unsafe { deque_push_back(self.channel(channel), data, size) }
    }
}
