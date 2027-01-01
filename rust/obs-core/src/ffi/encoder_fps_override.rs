//! The owner of an encoder's frame rate override (#7706): the video output that an
//! encoder with a frame rate divisor makes of the one it is attached to.
//!
//! The pointer stays in `struct obs_encoder`, with no copy here: the unchanged C
//! tests read and write it ("C-stored" in the ownership rules of
//! `docs/rust-port/testing-policy.md`). The encoder owns what it points to. Only
//! this module creates and frees it, and a freed one never stays in the field.
//!
//! No lock guards it, as in the original: whoever configures, detaches or destroys
//! an encoder does it on one thread while the encoder is not active.

use core::ffi::c_void;
use core::ptr::NonNull;

unsafe extern "C" {
    /// The address of `fps_override`.
    fn obs_encoder_fps_override_of(encoder: *mut c_void) -> *mut *mut c_void;
    #[expect(dead_code, reason = "stub")]
    fn obs_encoder_fps_override_create(video: *mut c_void, divisor: u32) -> *mut c_void;
    #[expect(dead_code, reason = "stub")]
    fn obs_encoder_fps_override_free(video: *mut c_void);
}

/// The frame rate override of one encoder.
#[derive(Debug)]
#[expect(dead_code, reason = "stub")]
pub struct EncoderFpsOverride(NonNull<*mut c_void>);

impl EncoderFpsOverride {
    /// # Safety
    /// `encoder` is live and outlives the value. No other thread writes the field
    /// while the value is used, nor reads it or uses the override while
    /// [`EncoderFpsOverride::create`] or [`EncoderFpsOverride::free`] runs.
    #[must_use]
    pub unsafe fn of(encoder: NonNull<c_void>) -> Self {
        // SAFETY: a live encoder, whose field has an address.
        Self(unsafe { NonNull::new_unchecked(obs_encoder_fps_override_of(encoder.as_ptr())) })
    }

    /// The override, which stays the encoder's.
    #[must_use]
    pub fn get(&self) -> Option<NonNull<c_void>> {
        todo!()
    }

    /// Makes an override that takes one of `divisor` frames of `video`. There is
    /// none for a NULL video or a divisor below 2. An older override is freed.
    ///
    /// # Safety
    /// `video` is a live video output that outlives the override, or NULL.
    pub unsafe fn create(&mut self, video: *mut c_void, divisor: u32) {
        let _ = (video, divisor);
        todo!()
    }

    /// Frees the override, if there is one.
    pub fn free(&mut self) {
        todo!()
    }
}
