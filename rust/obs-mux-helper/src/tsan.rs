//! Tells ThreadSanitizer about the queue's hand-offs, as `obs-util`'s
//! `ffi::tsan` does for libobs (#3507): the tsan pass does not instrument Rust,
//! so TSan does not see the queue's lock. Call both with that lock held.
//!
//! Without the `tsan` feature these calls compile to nothing.

use crate::queue::Queue;

/// What this thread did comes before a later [`acquire`] by another one.
pub fn release(queue: &Queue) {
    #[cfg(feature = "tsan")]
    // SAFETY: TSan only records the address; it does not read or write there.
    unsafe {
        sys::__tsan_release(core::ptr::from_ref(queue).cast_mut().cast());
    }
    #[cfg(not(feature = "tsan"))]
    let _ = queue;
}

/// What this thread does next comes after every earlier [`release`].
pub fn acquire(queue: &Queue) {
    #[cfg(feature = "tsan")]
    // SAFETY: as in [`release`].
    unsafe {
        sys::__tsan_acquire(core::ptr::from_ref(queue).cast_mut().cast());
    }
    #[cfg(not(feature = "tsan"))]
    let _ = queue;
}

#[cfg(feature = "tsan")]
mod sys {
    use core::ffi::c_void;

    unsafe extern "C" {
        pub fn __tsan_acquire(addr: *mut c_void);
        pub fn __tsan_release(addr: *mut c_void);
    }
}
