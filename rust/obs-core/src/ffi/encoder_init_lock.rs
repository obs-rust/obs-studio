//! The guard of an encoder's `init_mutex` (#7706), under which an encoder is
//! initialized, started, stopped, paired, bound to another video and shut down.
//!
//! The mutex stays in `struct obs_encoder`, because the unchanged C tests use it
//! there. [`EncoderInitLock::lock`] takes it, [`EncoderInitLock::try_lock`] only if no
//! other thread holds it, and dropping the value releases it.
//!
//! The mutex is recursive: a start that initializes the encoder, and a stop that shuts
//! it down, take it again on the same thread. Each value releases it once, so it stays
//! held until the last one is dropped. A thread that takes `outputs_mutex` too takes
//! that one first.
//!
//! No intentional differences from C.

use core::ffi::{c_int, c_void};
use core::marker::PhantomData;
use core::ptr::NonNull;

unsafe extern "C" {
    // C locks its own mutex: on Windows, Rust can link another pthread library.
    fn obs_encoder_init_lock_take(encoder: *mut c_void);
    fn obs_encoder_init_lock_try(encoder: *mut c_void) -> c_int;
    fn obs_encoder_init_lock_release(encoder: *mut c_void);
}

/// An encoder's `init_mutex`, held once by this thread.
#[derive(Debug)]
#[must_use = "dropping the value releases the mutex"]
pub struct EncoderInitLock {
    encoder: NonNull<c_void>,
    /// The thread that locks the mutex unlocks it: neither `Send` nor `Sync`.
    thread: PhantomData<*mut ()>,
}

impl Drop for EncoderInitLock {
    #[inline]
    fn drop(&mut self) {
        // SAFETY: a live encoder whose mutex this thread took for this value.
        unsafe { obs_encoder_init_lock_release(self.encoder.as_ptr()) };
    }
}

impl EncoderInitLock {
    /// Takes the mutex until the value is dropped.
    ///
    /// # Safety
    /// `encoder` is a live encoder that outlives the value.
    pub unsafe fn lock(encoder: NonNull<c_void>) -> Self {
        // SAFETY: a live encoder.
        unsafe { obs_encoder_init_lock_take(encoder.as_ptr()) };
        Self {
            encoder,
            thread: PhantomData,
        }
    }

    /// Takes the mutex if no other thread holds it, without waiting.
    ///
    /// # Errors
    /// What `pthread_mutex_trylock()` returned: the mutex was not taken.
    ///
    /// # Safety
    /// As [`EncoderInitLock::lock`].
    pub unsafe fn try_lock(encoder: NonNull<c_void>) -> Result<Self, c_int> {
        // SAFETY: a live encoder.
        match unsafe { obs_encoder_init_lock_try(encoder.as_ptr()) } {
            0 => Ok(Self {
                encoder,
                thread: PhantomData,
            }),
            error => Err(error),
        }
    }

    /// Whether this is the lock of `encoder`.
    #[must_use]
    pub fn is_of(&self, encoder: NonNull<c_void>) -> bool {
        self.encoder == encoder
    }
}
