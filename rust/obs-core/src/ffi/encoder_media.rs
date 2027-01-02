//! The owner of the outputs that an encoder is bound to (#7706): the `video_t` or
//! `audio_t` it encodes, and the video it had before GPU rescaling.
//!
//! The pointers stay in `struct obs_encoder`, with no copy here: the unchanged C
//! tests read and write them ("C-stored" in the ownership rules of
//! `docs/rust-port/testing-policy.md`).
//!
//! No single lock covers them: removing a view clears `media` under the core's
//! encoder list mutex, while the public getters read it without a lock. So every
//! access here is atomic. That makes the pointer safe to read, not what it points
//! to: the owner does not keep the output alive.
//!
//! Three helpers that are still C (`get_audio_info()`, `get_video_info()` and
//! `gpu_encode_available()` in `libobs/obs-encoder.c.h`) read `media` themselves.

use core::ffi::c_void;
use core::ptr::NonNull;
use core::sync::atomic::{AtomicPtr, Ordering};

use obs_util::ffi::tsan;

/// `struct obs_encoder_media`: where the pointers of an encoder are.
#[repr(C)]
#[derive(Debug)]
struct Fields {
    media: NonNull<*mut c_void>,
    original_video: NonNull<*mut c_void>,
}

unsafe extern "C" {
    fn obs_encoder_media_of(encoder: *mut c_void) -> Fields;
}

/// The outputs that one encoder is bound to.
#[derive(Debug)]
pub struct EncoderMedia(Fields);

impl EncoderMedia {
    /// # Safety
    /// `encoder` is live and outlives the value.
    #[must_use]
    pub unsafe fn of(encoder: NonNull<c_void>) -> Self {
        // SAFETY: a live encoder, whose fields have addresses.
        Self(unsafe { obs_encoder_media_of(encoder.as_ptr()) })
    }

    /// [`EncoderMedia::of`] for a pointer from C, `None` when it is NULL.
    ///
    /// # Safety
    /// As [`EncoderMedia::of`] when `encoder` is not NULL.
    #[must_use]
    pub unsafe fn of_ptr(encoder: *const c_void) -> Option<Self> {
        // SAFETY: the caller's promise.
        NonNull::new(encoder.cast_mut()).map(|encoder| unsafe { Self::of(encoder) })
    }

    /// One of the encoder's own pointers.
    #[inline]
    fn pointer(&self, field: NonNull<*mut c_void>) -> &AtomicPtr<c_void> {
        // SAFETY: a field of the live encoder. Every store to it is made here.
        unsafe { AtomicPtr::from_ptr(field.as_ptr()) }
    }

    /// `media`: the `video_t` or `audio_t` that is encoded, or NULL.
    #[must_use]
    pub fn media(&self) -> *mut c_void {
        let pointer = self.pointer(self.0.media);
        let value = pointer.load(Ordering::Acquire);
        // TSan does not see a Rust load: it acquires what the store released (#7016).
        tsan::acquire(pointer);
        value
    }

    /// Stores the output that is encoded; NULL for none.
    pub fn set_media(&self, value: *mut c_void) {
        let pointer = self.pointer(self.0.media);
        tsan::release(pointer);
        pointer.store(value, Ordering::Release);
    }

    /// `original_video`: the `video_t` from before GPU rescaling, or NULL.
    #[must_use]
    pub fn original_video(&self) -> *mut c_void {
        let pointer = self.pointer(self.0.original_video);
        let value = pointer.load(Ordering::Acquire);
        // TSan does not see a Rust load: it acquires what the store released (#7016).
        tsan::acquire(pointer);
        value
    }

    /// Stores the video to go back to; NULL for none.
    pub fn set_original_video(&self, value: *mut c_void) {
        let pointer = self.pointer(self.0.original_video);
        tsan::release(pointer);
        pointer.store(value, Ordering::Release);
    }
}
