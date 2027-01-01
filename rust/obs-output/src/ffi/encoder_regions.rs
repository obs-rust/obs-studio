//! The owner of an encoder's regions of interest (#7706): the list that a plugin,
//! a script or the frontend fills, and the count of its changes, which tells the
//! encoder plugin when to read the list again.
//!
//! Both stay in `struct obs_encoder`, with no copy here: the unchanged C tests
//! read and write them ("C-stored" in the ownership rules of
//! `docs/rust-port/testing-policy.md`).
//!
//! [`EncoderRegions`] is the way to them. [`EncoderRegions::lock`] takes the
//! encoder's own `roi_mutex` and dropping the value unlocks it. The mutex is not
//! recursive.
//!
//! [`peek_len`] and [`peek_changes`] read without the mutex, as the C getters do:
//! an encoder plugin may ask from the callback that lists the regions, on the
//! thread that holds the mutex. They can therefore meet a change on another
//! thread, so the two numbers are stored and read atomically. In C these are
//! plain accesses; the values are the same.
//!
//! No intentional differences from C.

use crate::encoder_roi::Roi;
use core::ffi::c_void;
use core::marker::PhantomData;
use core::ptr::NonNull;
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};
use obs_util::ffi::darray::{darray, darray_ensure_capacity};

/// `struct obs_encoder_regions`: where the list and its count of changes are.
#[repr(C)]
struct Fields {
    list: *mut darray,
    changes: *mut u32,
}

unsafe extern "C" {
    fn obs_encoder_regions_of(encoder: *mut c_void) -> Fields;
    // C locks its own mutex: on Windows, Rust can link another pthread library.
    fn obs_encoder_regions_lock(encoder: *mut c_void);
    fn obs_encoder_regions_unlock(encoder: *mut c_void);
}

/// An encoder's regions, for as long as this thread holds `roi_mutex`.
#[derive(Debug)]
pub struct EncoderRegions {
    encoder: NonNull<c_void>,
    /// The thread that locks the mutex unlocks it: neither `Send` nor `Sync`.
    thread: PhantomData<*mut ()>,
}

/// `roi.num` of a live encoder.
///
/// # Safety
/// `encoder` is live for `'a`.
unsafe fn len_of<'a>(encoder: NonNull<c_void>) -> &'a AtomicUsize {
    // SAFETY: an aligned field of the live encoder; the accesses that can meet
    // one on another thread all go through this.
    unsafe { AtomicUsize::from_ptr(&raw mut (*obs_encoder_regions_of(encoder.as_ptr()).list).num) }
}

/// `roi_increment` of a live encoder.
///
/// # Safety
/// As [`len_of`].
unsafe fn changes_of<'a>(encoder: NonNull<c_void>) -> &'a AtomicU32 {
    // SAFETY: as in `len_of`.
    unsafe { AtomicU32::from_ptr(obs_encoder_regions_of(encoder.as_ptr()).changes) }
}

/// How many regions there are, without the mutex.
///
/// # Safety
/// `encoder` is a live encoder.
#[must_use]
pub unsafe fn peek_len(encoder: NonNull<c_void>) -> usize {
    // SAFETY: a live encoder.
    unsafe { len_of(encoder) }.load(Relaxed)
}

/// The count of changes, without the mutex.
///
/// # Safety
/// As [`peek_len`].
#[must_use]
pub unsafe fn peek_changes(encoder: NonNull<c_void>) -> u32 {
    // SAFETY: a live encoder.
    unsafe { changes_of(encoder) }.load(Relaxed)
}

impl Drop for EncoderRegions {
    #[inline]
    fn drop(&mut self) {
        // SAFETY: a live encoder whose mutex `lock` took on this thread.
        unsafe { obs_encoder_regions_unlock(self.encoder.as_ptr()) };
    }
}

// SAFETY (every method): the list of the live encoder, which no other thread
// changes until the value is dropped. Its array has `num` valid `Roi`, allocated
// by bmem.
impl EncoderRegions {
    /// Takes `roi_mutex` until the value is dropped.
    ///
    /// # Safety
    /// `encoder` is a live encoder that outlives the value, and this thread does
    /// not hold its `roi_mutex`.
    #[must_use]
    pub unsafe fn lock(encoder: NonNull<c_void>) -> Self {
        // SAFETY: a live encoder whose mutex this thread does not hold.
        unsafe { obs_encoder_regions_lock(encoder.as_ptr()) };
        Self {
            encoder,
            thread: PhantomData,
        }
    }

    #[inline]
    fn list(&self) -> *mut darray {
        // SAFETY: a live encoder.
        unsafe { obs_encoder_regions_of(self.encoder.as_ptr()).list }
    }

    /// How many regions there are.
    #[must_use]
    pub fn len(&self) -> usize {
        // SAFETY: see the impl.
        unsafe { peek_len(self.encoder) }
    }

    /// Whether there are no regions.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Adds a region at the end.
    pub fn push(&mut self, region: &Roi) {
        let len = self.len();
        // SAFETY: see the impl; the array has room for one more after the first
        // call, and the region is in the list only once its bytes are.
        unsafe {
            darray_ensure_capacity(size_of::<Roi>(), self.list(), len + 1);
            (*self.list()).array.cast::<Roi>().add(len).write(*region);
            len_of(self.encoder).store(len + 1, Relaxed);
        }
    }

    /// Keeps the first `len` regions, and the allocation.
    pub fn truncate(&mut self, len: usize) {
        if len < self.len() {
            // SAFETY: see the impl.
            unsafe { len_of(self.encoder) }.store(len, Relaxed);
        }
    }

    /// The region at `index`, `None` when there is none. It moves when the list
    /// changes.
    #[must_use]
    pub fn get(&mut self, index: usize) -> Option<&mut Roi> {
        if index >= self.len() {
            return None;
        }
        // SAFETY: see the impl; there is such a region, borrowed from the guard.
        Some(unsafe { &mut *(*self.list()).array.cast::<Roi>().add(index) })
    }

    /// The count of changes.
    #[must_use]
    pub fn changes(&self) -> u32 {
        // SAFETY: see the impl.
        unsafe { peek_changes(self.encoder) }
    }

    /// Stores the count of changes.
    pub fn set_changes(&mut self, changes: u32) {
        // SAFETY: see the impl.
        unsafe { changes_of(self.encoder) }.store(changes, Relaxed);
    }
}
