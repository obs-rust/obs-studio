//! The owner of an encoder's state flags (#7706): whether it is connected, whether
//! it is paused, and whether its plugin instance is ready.
//!
//! The flags stay in `struct obs_encoder`, with no copy here: the unchanged C tests
//! read and write them ("C-stored" in the ownership rules of
//! `docs/rust-port/testing-policy.md`).
//!
//! Any thread may use them. `active` and `paused` are atomic in C, and keep that
//! order here. `initialized` is a plain `bool` there, which most code uses under the
//! encoder's `init_mutex`, but not all: an encode error clears it on the encode
//! thread without the mutex, and the setters read it without one. So it is atomic
//! here too, without an order: it does not say what else a thread may read.

use core::ffi::c_void;
use core::ptr::NonNull;
use core::sync::atomic::{AtomicBool, Ordering};

use obs_util::ffi::tsan;

/// `struct obs_encoder_state`: where the flags of an encoder are.
#[repr(C)]
#[derive(Debug)]
struct Fields {
    active: NonNull<bool>,
    paused: NonNull<bool>,
    initialized: NonNull<bool>,
}

unsafe extern "C" {
    fn obs_encoder_state_of(encoder: *mut c_void) -> Fields;
}

/// The state flags of one encoder.
#[derive(Debug)]
pub struct EncoderState(Fields);

impl EncoderState {
    /// # Safety
    /// `encoder` is live and outlives the value.
    #[must_use]
    pub unsafe fn of(encoder: NonNull<c_void>) -> Self {
        // SAFETY: a live encoder, whose fields have addresses.
        Self(unsafe { obs_encoder_state_of(encoder.as_ptr()) })
    }

    /// One of the encoder's own flags.
    #[inline]
    fn flag(&self, flag: NonNull<bool>) -> &AtomicBool {
        // SAFETY: a flag of the live encoder. Every other access to it is atomic too:
        // through this module, or C's os_atomic_*.
        unsafe { AtomicBool::from_ptr(flag.as_ptr()) }
    }

    /// `active`: the encoder is connected to its video or audio.
    #[must_use]
    pub fn active(&self) -> bool {
        let flag = self.flag(self.0.active);
        let value = flag.load(Ordering::SeqCst);
        // TSan does not see a Rust load: it acquires what the store released (#7016).
        tsan::acquire(flag);
        value
    }

    /// Stores whether the encoder is connected.
    pub fn set_active(&self, value: bool) {
        let flag = self.flag(self.0.active);
        tsan::release(flag);
        flag.store(value, Ordering::SeqCst);
    }

    /// `paused`: the encoder drops what it gets.
    #[must_use]
    pub fn paused(&self) -> bool {
        let flag = self.flag(self.0.paused);
        let value = flag.load(Ordering::SeqCst);
        // TSan does not see a Rust load: it acquires what the store released (#7016).
        tsan::acquire(flag);
        value
    }

    /// Stores whether the encoder is paused.
    pub fn set_paused(&self, value: bool) {
        let flag = self.flag(self.0.paused);
        tsan::release(flag);
        flag.store(value, Ordering::SeqCst);
    }

    /// `initialized`: the plugin has an instance, set up for the current settings.
    #[must_use]
    pub fn initialized(&self) -> bool {
        self.flag(self.0.initialized).load(Ordering::Relaxed)
    }

    /// Stores whether the plugin instance is ready.
    pub fn set_initialized(&self, value: bool) {
        self.flag(self.0.initialized)
            .store(value, Ordering::Relaxed);
    }
}
