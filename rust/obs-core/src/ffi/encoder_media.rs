//! The owner of the outputs that an encoder is bound to (#7706): the `video_t` or
//! `audio_t` it encodes, and the video it had before GPU rescaling.
//!
//! The pointers stay in `struct obs_encoder`, with no copy here: the unchanged C
//! tests read and write them ("C-stored" in the ownership rules of
//! `docs/rust-port/testing-policy.md`).
//!
//! No single lock covers them: removing a view clears `media` under the core's
//! encoder list mutex, while the public getters read it without a lock. So every
//! access is atomic. That makes the pointer safe to read, not what it points to:
//! the owner does not keep the output alive.

use core::ffi::c_void;
use core::ptr::NonNull;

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
#[expect(dead_code, reason = "stub")]
pub struct EncoderMedia(Fields);

impl EncoderMedia {
    /// # Safety
    /// `encoder` is live and outlives the value.
    #[must_use]
    pub unsafe fn of(encoder: NonNull<c_void>) -> Self {
        // SAFETY: a live encoder, whose fields have addresses.
        Self(unsafe { obs_encoder_media_of(encoder.as_ptr()) })
    }

    /// `media`: the `video_t` or `audio_t` that is encoded, or NULL.
    #[must_use]
    pub fn media(&self) -> *mut c_void {
        todo!()
    }

    /// Stores the output that is encoded; NULL for none.
    pub fn set_media(&self, value: *mut c_void) {
        let _ = value;
        todo!()
    }

    /// `original_video`: the `video_t` from before GPU rescaling, or NULL.
    #[must_use]
    pub fn original_video(&self) -> *mut c_void {
        todo!()
    }

    /// Stores the video to go back to; NULL for none.
    pub fn set_original_video(&self, value: *mut c_void) {
        let _ = value;
        todo!()
    }
}
