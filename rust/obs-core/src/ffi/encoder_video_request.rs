//! The owner of what video an encoder asks for (#7706): its scaled size, how the
//! GPU scales to it, and the format, color space and range that it prefers.
//!
//! The fields stay in `struct obs_encoder`, with no copy here: the unchanged C
//! tests read and write them ("C-stored" in the ownership rules of
//! `docs/rust-port/testing-policy.md`).
//!
//! No lock guards them, as in the original: whoever configures an encoder does it
//! on one thread before the encoder starts. The start then reads them.
//!
//! The enum values are kept as C stores them: a caller may pass any number.

use core::ffi::{c_int, c_void};
use core::ptr::NonNull;

/// `struct obs_encoder_video_request`: where the fields of an encoder are.
#[repr(C)]
#[derive(Debug)]
struct Fields {
    r#type: *const c_int,
    scaled_width: *mut u32,
    scaled_height: *mut u32,
    gpu_scale_type: *mut c_int,
    preferred_format: *mut u32,
    preferred_space: *mut u32,
    preferred_range: *mut u32,
}

unsafe extern "C" {
    fn obs_encoder_video_request_of(encoder: *mut c_void) -> Fields;
}

/// What video one encoder asks for.
#[derive(Debug)]
pub struct EncoderVideoRequest(Fields);

impl EncoderVideoRequest {
    /// # Safety
    /// `encoder` is live and outlives the value. No other thread writes the fields
    /// while the value is used, nor reads them while a `set_` method runs.
    #[must_use]
    pub unsafe fn of(encoder: NonNull<c_void>) -> Self {
        // SAFETY: a live encoder.
        Self(unsafe { obs_encoder_video_request_of(encoder.as_ptr()) })
    }

    /// [`EncoderVideoRequest::of`] for a pointer from C, `None` when it is NULL.
    ///
    /// # Safety
    /// As [`EncoderVideoRequest::of`] when `encoder` is not NULL.
    #[must_use]
    pub unsafe fn of_ptr(encoder: *const c_void) -> Option<Self> {
        // SAFETY: the caller's promise.
        NonNull::new(encoder.cast_mut()).map(|encoder| unsafe { Self::of(encoder) })
    }

    /// `info.type`, an `enum obs_encoder_type`: the request is a video encoder's only.
    #[must_use]
    pub fn kind(&self) -> c_int {
        // SAFETY: a field of the live encoder, which no thread writes now.
        unsafe { *self.0.r#type }
    }

    /// `scaled_width` and `scaled_height`, 0 for the size of the video.
    #[must_use]
    pub fn scaled_size(&self) -> (u32, u32) {
        // SAFETY: fields of the live encoder, which no thread writes now.
        unsafe { (*self.0.scaled_width, *self.0.scaled_height) }
    }

    /// Stores the size to scale to.
    pub fn set_scaled_size(&mut self, width: u32, height: u32) {
        // SAFETY: fields of the live encoder, which only this thread uses now.
        unsafe {
            *self.0.scaled_width = width;
            *self.0.scaled_height = height;
        }
    }

    /// `gpu_scale_type`, an `enum obs_scale_type`.
    #[must_use]
    pub fn gpu_scale_type(&self) -> c_int {
        // SAFETY: a field of the live encoder, which no thread writes now.
        unsafe { *self.0.gpu_scale_type }
    }

    /// Stores how the GPU scales.
    pub fn set_gpu_scale_type(&mut self, value: c_int) {
        // SAFETY: a field of the live encoder, which only this thread uses now.
        unsafe { *self.0.gpu_scale_type = value };
    }

    /// `preferred_format`, an `enum video_format`.
    #[must_use]
    pub fn format(&self) -> u32 {
        // SAFETY: a field of the live encoder, which no thread writes now.
        unsafe { *self.0.preferred_format }
    }

    /// Stores the preferred format.
    pub fn set_format(&mut self, value: u32) {
        // SAFETY: a field of the live encoder, which only this thread uses now.
        unsafe { *self.0.preferred_format = value };
    }

    /// `preferred_space`, an `enum video_colorspace`.
    #[must_use]
    pub fn color_space(&self) -> u32 {
        // SAFETY: a field of the live encoder, which no thread writes now.
        unsafe { *self.0.preferred_space }
    }

    /// Stores the preferred color space.
    pub fn set_color_space(&mut self, value: u32) {
        // SAFETY: a field of the live encoder, which only this thread uses now.
        unsafe { *self.0.preferred_space = value };
    }

    /// `preferred_range`, an `enum video_range_type`.
    #[must_use]
    pub fn range(&self) -> u32 {
        // SAFETY: a field of the live encoder, which no thread writes now.
        unsafe { *self.0.preferred_range }
    }

    /// Stores the preferred range.
    pub fn set_range(&mut self, value: u32) {
        // SAFETY: a field of the live encoder, which only this thread uses now.
        unsafe { *self.0.preferred_range = value };
    }
}
