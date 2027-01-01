//! The owner of how an encoder counts time (#7706): its timebase, and the frame
//! rate divisor that says which video frames it takes.
//!
//! The fields stay in `struct obs_encoder`, with no copy here: the unchanged C
//! tests read and write them ("C-stored" in the ownership rules of
//! `docs/rust-port/testing-policy.md`).
//!
//! No lock guards them, as in the original. Creating the encoder, attaching its
//! video or audio and the public setter write them while the encoder is not
//! active. The encode thread, the interleaving and the getters then read them. The
//! GPU encode loop reads them too, still in C (#7707).

use core::ffi::c_void;
use core::ptr::NonNull;

/// `struct obs_encoder_timebase`: where the fields of an encoder are.
#[repr(C)]
#[derive(Debug)]
struct Fields {
    timebase_num: *mut u32,
    timebase_den: *mut u32,
    frame_rate_divisor: *mut u32,
}

unsafe extern "C" {
    fn obs_encoder_timebase_of(encoder: *mut c_void) -> Fields;
}

/// The timebase and the frame rate divisor of one encoder.
#[derive(Debug)]
pub struct EncoderTimebase(Fields);

impl EncoderTimebase {
    /// # Safety
    /// `encoder` is live and outlives the value. No other thread writes the fields
    /// while the value is used, nor reads them while a `set_` method runs.
    #[must_use]
    pub unsafe fn of(encoder: NonNull<c_void>) -> Self {
        // SAFETY: a live encoder.
        Self(unsafe { obs_encoder_timebase_of(encoder.as_ptr()) })
    }

    /// `timebase_num`: the numerator, per frame of the video output.
    #[must_use]
    pub fn num(&self) -> u32 {
        // SAFETY: a field of the live encoder, which no thread writes now.
        unsafe { *self.0.timebase_num }
    }

    /// `timebase_den`: the denominator.
    #[must_use]
    pub fn den(&self) -> u32 {
        // SAFETY: as in `num`.
        unsafe { *self.0.timebase_den }
    }

    /// Stores the timebase of the attached video or audio.
    pub fn set(&mut self, num: u32, den: u32) {
        // SAFETY: fields of the live encoder, which only this thread uses now.
        unsafe {
            *self.0.timebase_num = num;
            *self.0.timebase_den = den;
        }
    }

    /// `frame_rate_divisor`: the encoder takes one of so many video frames.
    #[must_use]
    pub fn divisor(&self) -> u32 {
        // SAFETY: as in `num`.
        unsafe { *self.0.frame_rate_divisor }
    }

    /// Stores the frame rate divisor.
    pub fn set_divisor(&mut self, divisor: u32) {
        // SAFETY: as in `set`.
        unsafe { *self.0.frame_rate_divisor = divisor };
    }
}
