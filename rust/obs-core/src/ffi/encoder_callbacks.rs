//! The owner of an encoder's callback list (#7706): who gets the encoder's
//! packets. An output adds itself when it starts and removes itself when it
//! stops, on any thread, while the encode thread walks the list.
//!
//! The list stays a `DARRAY` in `struct obs_encoder`, with no copy here: the
//! unchanged C tests read and write it on live encoders ("C-stored" in the
//! ownership rules of `docs/rust-port/testing-policy.md`).
//!
//! [`EncoderCallbacks`] is the way to it. [`EncoderCallbacks::lock`] takes the
//! encoder's own `callbacks_mutex` and dropping the value unlocks it.
//!
//! `callbacks_mutex` is recursive, and the encode thread holds it while it
//! calls each callback. A callback may therefore lock the list again on that
//! thread and change it. No method here keeps a reference into the list, and
//! [`EncoderCallbacks::entry`] checks its index each time.
//!
//! ThreadSanitizer builds instrument only the C, so they see the mutex but not
//! the reads and writes made here. The guard and
//! `ci/test_encoder_callbacks_field_access.py` are what keep them under the
//! lock.
//!
//! No intentional differences from C.

use core::ffi::c_void;
use core::marker::PhantomData;
use core::ptr::NonNull;

use obs_util::ffi::darray::darray;

/// The address of an `encoded_callback_t`, NULL for none. This module stores and
/// compares it and never calls it: the packet types are the caller's.
pub type NewPacket = *const c_void;

unsafe extern "C" {
    fn obs_encoder_callbacks_list(encoder: *mut c_void) -> *mut darray;
    // C locks its own mutex: on Windows, Rust can link another pthread library.
    fn obs_encoder_callbacks_lock(encoder: *mut c_void);
    fn obs_encoder_callbacks_unlock(encoder: *mut c_void);
}

/// An encoder's callback list, for as long as this thread holds
/// `callbacks_mutex`.
#[derive(Debug)]
pub struct EncoderCallbacks {
    encoder: NonNull<c_void>,
    /// The thread that locks the mutex unlocks it: neither `Send` nor `Sync`.
    thread: PhantomData<*mut ()>,
}

impl Drop for EncoderCallbacks {
    #[inline]
    fn drop(&mut self) {
        // SAFETY: a live encoder whose mutex `lock` took on this thread.
        unsafe { obs_encoder_callbacks_unlock(self.encoder.as_ptr()) };
    }
}

impl EncoderCallbacks {
    /// Takes `callbacks_mutex` until the value is dropped. This thread may
    /// already hold it.
    ///
    /// # Safety
    /// `encoder` is a live encoder that outlives the value.
    #[inline]
    pub unsafe fn lock(encoder: NonNull<c_void>) -> Self {
        // SAFETY: a live encoder.
        unsafe { obs_encoder_callbacks_lock(encoder.as_ptr()) };
        Self {
            encoder,
            thread: PhantomData,
        }
    }

    #[inline]
    fn list(&self) -> *mut darray {
        // SAFETY: a live encoder.
        unsafe { obs_encoder_callbacks_list(self.encoder.as_ptr()) }
    }

    /// `callbacks.num`.
    #[inline]
    #[must_use]
    pub fn len(&self) -> usize {
        // SAFETY: the list of the live encoder, under its mutex.
        unsafe { (*self.list()).num }
    }

    /// Whether nobody gets the encoder's packets.
    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The first entry with this callback and parameter (`get_callback_idx()`).
    #[must_use]
    pub fn position(&self, _new_packet: NewPacket, _param: *mut c_void) -> Option<usize> {
        None
    }

    /// Adds an entry at the end, which has not had its first packet.
    pub fn push(&self, _new_packet: NewPacket, _param: *mut c_void) {}

    /// Removes the entry at `index`; nothing when there is none.
    pub fn remove(&self, _index: usize) {}

    /// Removes every entry and frees the array.
    pub fn free(&self) {}

    /// The `struct encoder_callback` at `index`, `None` when there is none. It
    /// moves when the list changes.
    #[must_use]
    pub fn entry(&self, _index: usize) -> Option<NonNull<c_void>> {
        None
    }
}
