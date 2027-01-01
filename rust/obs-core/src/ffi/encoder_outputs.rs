//! The owner of an encoder's output list (#7706): the outputs that use the
//! encoder. An output adds and removes itself, while a failed encoder walks the
//! list to stop them, and the end-capture thread walks it to see whether one still
//! needs the encoder.
//!
//! The list stays a `DARRAY` in `struct obs_encoder`, with no copy here: the
//! unchanged C tests read and write it ("C-stored" in the ownership rules of
//! `docs/rust-port/testing-policy.md`), and the GPU encode loop, still C, reads it.
//!
//! [`EncoderOutputs`] is the way to it. [`EncoderOutputs::lock`] takes the
//! encoder's own `outputs_mutex`, [`EncoderOutputs::try_lock`] only if nobody
//! holds it, and dropping the value unlocks it. The mutex is not recursive.
//!
//! A forced stop runs under the lock and must not change the list through here.
//! No method keeps a reference into the list, and [`EncoderOutputs::get`] checks
//! its index each time.
//!
//! No intentional differences from C.

use core::ffi::{c_int, c_void};
use core::marker::PhantomData;
use core::ptr::NonNull;

use obs_util::ffi::darray::{darray, darray_erase, darray_push_back};

/// A `struct obs_output`. This module stores and compares it and never reads it.
pub type OutputPtr = NonNull<c_void>;

/// The size of one entry, `struct obs_output *`.
const ENTRY: usize = size_of::<*mut c_void>();

unsafe extern "C" {
    fn obs_encoder_outputs_list(encoder: *mut c_void) -> *mut darray;
    // C locks its own mutex: on Windows, Rust can link another pthread library.
    fn obs_encoder_outputs_lock(encoder: *mut c_void);
    fn obs_encoder_outputs_trylock(encoder: *mut c_void) -> c_int;
    fn obs_encoder_outputs_unlock(encoder: *mut c_void);
}

/// An encoder's output list, for as long as this thread holds `outputs_mutex`.
#[derive(Debug)]
pub struct EncoderOutputs {
    encoder: NonNull<c_void>,
    /// The thread that locks the mutex unlocks it: neither `Send` nor `Sync`.
    thread: PhantomData<*mut ()>,
}

impl Drop for EncoderOutputs {
    #[inline]
    fn drop(&mut self) {
        // SAFETY: a live encoder whose mutex this thread took.
        unsafe { obs_encoder_outputs_unlock(self.encoder.as_ptr()) };
    }
}

// SAFETY (every method): the list of the live encoder, which this thread has to
// itself until the value is dropped. Its array has `num` valid pointers, allocated
// by bmem. No method keeps a reference or calls out.
impl EncoderOutputs {
    /// Takes `outputs_mutex` until the value is dropped.
    ///
    /// # Safety
    /// `encoder` is a live encoder that outlives the value, and this thread does
    /// not hold its `outputs_mutex`.
    #[must_use]
    pub unsafe fn lock(encoder: NonNull<c_void>) -> Self {
        // SAFETY: a live encoder whose mutex this thread does not hold.
        unsafe { obs_encoder_outputs_lock(encoder.as_ptr()) };
        Self {
            encoder,
            thread: PhantomData,
        }
    }

    /// Takes `outputs_mutex` if nobody holds it, without waiting.
    ///
    /// # Errors
    /// What `pthread_mutex_trylock()` returned: the mutex was not taken.
    ///
    /// # Safety
    /// As [`EncoderOutputs::lock`].
    pub unsafe fn try_lock(encoder: NonNull<c_void>) -> Result<Self, c_int> {
        // SAFETY: a live encoder whose mutex this thread does not hold.
        match unsafe { obs_encoder_outputs_trylock(encoder.as_ptr()) } {
            0 => Ok(Self {
                encoder,
                thread: PhantomData,
            }),
            error => Err(error),
        }
    }

    #[inline]
    fn list(&self) -> *mut darray {
        // SAFETY: a live encoder.
        unsafe { obs_encoder_outputs_list(self.encoder.as_ptr()) }
    }

    /// How many outputs there are.
    #[must_use]
    pub fn len(&self) -> usize {
        // SAFETY: see the impl.
        unsafe { (*self.list()).num }
    }

    /// Whether no output uses the encoder.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The output at `index`, `None` when there is none.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<OutputPtr> {
        if index >= self.len() {
            return None;
        }
        // SAFETY: see the impl; there is such an entry.
        NonNull::new(unsafe { *(*self.list()).array.cast::<*mut c_void>().add(index) })
    }

    /// Adds an output at the end, also when it is in the list already.
    pub fn push(&mut self, output: OutputPtr) {
        let entry = output.as_ptr();
        // SAFETY: see the impl; the pointer is copied.
        unsafe { darray_push_back(ENTRY, self.list(), (&raw const entry).cast()) };
    }

    /// Removes the entry at `index` and keeps the order of the rest; nothing when
    /// there is none.
    pub fn remove(&mut self, index: usize) {
        if index < self.len() {
            // SAFETY: see the impl; there is such an entry.
            unsafe { darray_erase(ENTRY, self.list(), index) };
        }
    }
}
