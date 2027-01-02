//! The owner of what an encoder's encode thread keeps from frame to frame (#7706):
//! whether its GPU encode failed, which frames its divisor skips, and the settings
//! updates it still has to apply.
//!
//! The fields stay in `struct obs_encoder`, with no copy here: the unchanged C tests
//! read and write them ("C-stored" in the ownership rules of
//! `docs/rust-port/testing-policy.md`).
//!
//! - `gpu_encode_failed` is atomic in C, and keeps that order here.
//! - `reconfigure_requested` is a plain `bool` in C, but `obs_encoder_update()` sets it
//!   on its caller's thread while the encode thread reads and clears it. So it is atomic
//!   here: a thread that sees the request also sees the settings stored before it.
//! - `frame_rate_divisor_counter` belongs to the encode thread. Only a shutdown, which
//!   has no encode thread, touches it from elsewhere.
//! - The times of the group reconfigure are used under the group's mutex.

use core::ffi::c_void;
use core::ptr::NonNull;

/// `struct obs_encoder_loop_state`: where the fields of an encoder are.
#[repr(C)]
#[derive(Debug)]
struct Fields {
    gpu_encode_failed: NonNull<bool>,
    frame_rate_divisor_counter: NonNull<u32>,
    reconfigure_requested: NonNull<bool>,
    last_reconfigure_request: NonNull<u64>,
    last_handled_reconfigure_request: NonNull<u64>,
}

unsafe extern "C" {
    fn obs_encoder_loop_state_of(encoder: *mut c_void) -> Fields;
}

/// The times of an encoder's group reconfigure, as it last saw and handled them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReconfigureTimes {
    /// `last_reconfigure_request`.
    pub request: u64,
    /// `last_handled_reconfigure_request`.
    pub handled: u64,
}

/// What the encode thread of one encoder keeps.
#[derive(Debug)]
#[expect(dead_code, reason = "stub")]
pub struct EncoderLoopState(Fields);

impl EncoderLoopState {
    /// # Safety
    /// `encoder` is live and outlives the value. While the value is used, no other thread
    /// uses the divisor counter, and the times are used under the group's mutex.
    #[must_use]
    pub unsafe fn of(encoder: NonNull<c_void>) -> Self {
        // SAFETY: a live encoder, whose fields have addresses.
        Self(unsafe { obs_encoder_loop_state_of(encoder.as_ptr()) })
    }

    /// `gpu_encode_failed`: a GPU encode failed, and the encoder takes no more frames.
    #[must_use]
    pub fn gpu_encode_failed(&self) -> bool {
        todo!()
    }

    /// Stores whether a GPU encode failed.
    pub fn set_gpu_encode_failed(&self, failed: bool) {
        let _ = failed;
        todo!()
    }

    /// `frame_rate_divisor_counter`: the frames since the last one taken, 0 to take one.
    #[must_use]
    pub fn divisor_counter(&self) -> u32 {
        todo!()
    }

    /// Stores the divisor counter.
    pub fn set_divisor_counter(&self, counter: u32) {
        let _ = counter;
        todo!()
    }

    /// `reconfigure_requested`: the next frame applies the settings first.
    #[must_use]
    pub fn reconfigure_requested(&self) -> bool {
        todo!()
    }

    /// Requests a settings update, or clears the request.
    pub fn set_reconfigure_requested(&self, requested: bool) {
        let _ = requested;
        todo!()
    }

    /// The times of the group reconfigure.
    #[must_use]
    pub fn reconfigure_times(&self) -> ReconfigureTimes {
        todo!()
    }

    /// Stores the times of the group reconfigure.
    pub fn set_reconfigure_times(&self, times: ReconfigureTimes) {
        let _ = times;
        todo!()
    }
}
