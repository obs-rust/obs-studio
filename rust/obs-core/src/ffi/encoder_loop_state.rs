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
use core::sync::atomic::{AtomicBool, Ordering};

use obs_util::ffi::tsan;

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

    /// One of the encoder's own flags.
    #[inline]
    fn flag(&self, flag: NonNull<bool>) -> &AtomicBool {
        // SAFETY: a flag of the live encoder. Every other access to it is atomic too:
        // through this module, or C's os_atomic_*.
        unsafe { AtomicBool::from_ptr(flag.as_ptr()) }
    }

    /// `gpu_encode_failed`: a GPU encode failed, and the encoder takes no more frames.
    #[must_use]
    pub fn gpu_encode_failed(&self) -> bool {
        let flag = self.flag(self.0.gpu_encode_failed);
        let failed = flag.load(Ordering::SeqCst);
        // TSan does not see a Rust load: it acquires what the store released (#7016).
        tsan::acquire(flag);
        failed
    }

    /// Stores whether a GPU encode failed.
    pub fn set_gpu_encode_failed(&self, failed: bool) {
        let flag = self.flag(self.0.gpu_encode_failed);
        tsan::release(flag);
        flag.store(failed, Ordering::SeqCst);
    }

    /// `frame_rate_divisor_counter`: the frames since the last one taken, 0 to take one.
    #[must_use]
    pub fn divisor_counter(&self) -> u32 {
        // SAFETY: a field of the live encoder, which only this thread uses.
        unsafe { self.0.frame_rate_divisor_counter.read() }
    }

    /// Stores the divisor counter.
    pub fn set_divisor_counter(&self, counter: u32) {
        // SAFETY: as in `divisor_counter`.
        unsafe { self.0.frame_rate_divisor_counter.write(counter) }
    }

    /// `reconfigure_requested`: the next frame applies the settings first.
    #[must_use]
    pub fn reconfigure_requested(&self) -> bool {
        let flag = self.flag(self.0.reconfigure_requested);
        let requested = flag.load(Ordering::Acquire);
        tsan::acquire(flag);
        requested
    }

    /// Requests a settings update, or clears the request.
    pub fn set_reconfigure_requested(&self, requested: bool) {
        let flag = self.flag(self.0.reconfigure_requested);
        tsan::release(flag);
        flag.store(requested, Ordering::Release);
    }

    /// The times of the group reconfigure.
    #[must_use]
    pub fn reconfigure_times(&self) -> ReconfigureTimes {
        // SAFETY: fields of the live encoder, under the group's mutex.
        unsafe {
            ReconfigureTimes {
                request: self.0.last_reconfigure_request.read(),
                handled: self.0.last_handled_reconfigure_request.read(),
            }
        }
    }

    /// Stores the times of the group reconfigure.
    pub fn set_reconfigure_times(&self, times: ReconfigureTimes) {
        // SAFETY: as in `reconfigure_times`.
        unsafe {
            self.0.last_reconfigure_request.write(times.request);
            self.0.last_handled_reconfigure_request.write(times.handled);
        }
    }
}
