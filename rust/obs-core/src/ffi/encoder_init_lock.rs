//! The guard of an encoder's `init_mutex` (#7706). Stubs: see the GREEN commit.

use core::ffi::{c_int, c_void};
use core::ptr::NonNull;

/// An encoder's `init_mutex`, held once by this thread.
#[derive(Debug)]
pub struct EncoderInitLock;

impl EncoderInitLock {
    /// Takes the mutex until the value is dropped.
    ///
    /// # Safety
    /// `encoder` is a live encoder that outlives the value.
    pub unsafe fn lock(encoder: NonNull<c_void>) -> Self {
        let _ = encoder;
        todo!()
    }

    /// Takes the mutex if no other thread holds it, without waiting.
    ///
    /// # Errors
    /// What `pthread_mutex_trylock()` returned: the mutex was not taken.
    ///
    /// # Safety
    /// As [`EncoderInitLock::lock`].
    pub unsafe fn try_lock(encoder: NonNull<c_void>) -> Result<Self, c_int> {
        let _ = encoder;
        todo!()
    }

    /// Whether this is the lock of `encoder`.
    #[must_use]
    pub fn is_of(&self, encoder: NonNull<c_void>) -> bool {
        let _ = encoder;
        todo!()
    }
}
