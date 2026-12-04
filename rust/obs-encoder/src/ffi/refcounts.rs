//! C ABI for the encoder strong release and weak promotion over the unchanged
//! private C control. No layout crosses the seam: the C adapter projects the
//! context control, the weak counts and the stored encoder, and keeps the
//! static inline count helpers' exact semantics.
use crate::refcounts::{self, Host};
use core::ffi::c_void;

unsafe extern "C" {
    fn obs_encoder_refcounts_control(encoder: *mut c_void) -> *mut c_void;
    fn obs_encoder_refcounts_release_strong(control: *mut c_void) -> bool;
    fn obs_encoder_refcounts_get_ref(control: *mut c_void) -> bool;
    fn obs_encoder_refcounts_encoder(control: *mut c_void) -> *mut c_void;
    fn obs_encoder_refcounts_destroy(encoder: *mut c_void);
    fn obs_encoder_refcounts_release_weak(control: *mut c_void);
}

struct Native;

impl Host for Native {
    type Encoder = *mut c_void;
    type Control = *mut c_void;

    fn control(&mut self, encoder: Self::Encoder) -> Self::Control {
        // SAFETY: the core only passes a live encoder; a live encoder owns its
        // control, as the original get_weak() assumes.
        unsafe { obs_encoder_refcounts_control(encoder) }
    }

    fn release_strong(&mut self, control: Self::Control) -> bool {
        // SAFETY: the caller owns a strong reference, which keeps the control
        // and its counts alive across the decrement.
        unsafe { obs_encoder_refcounts_release_strong(control) }
    }

    fn destroy(&mut self, encoder: Self::Encoder) {
        // SAFETY: the last strong owner destroys the encoder exactly once; it
        // may free the encoder, which is never read again afterwards.
        unsafe { obs_encoder_refcounts_destroy(encoder) };
    }

    fn release_weak(&mut self, control: Self::Control) {
        // SAFETY: the encoder's own weak reference keeps the control alive
        // across destroy; this releases exactly that reference, as C does.
        unsafe { obs_encoder_refcounts_release_weak(control) };
    }

    fn promote(&mut self, control: Self::Control) -> bool {
        // SAFETY: a weak owner retains the control throughout the promotion.
        unsafe { obs_encoder_refcounts_get_ref(control) }
    }

    fn encoder(&mut self, control: Self::Control) -> Option<Self::Encoder> {
        // SAFETY: the control is retained and its stored encoder pointer is
        // immutable for the control's whole lifetime.
        let encoder = unsafe { obs_encoder_refcounts_encoder(control) };
        (!encoder.is_null()).then_some(encoder)
    }
}

/// # Safety
/// A non-NULL encoder is live and owns a strong reference. The final release
/// destroys it, so callers synchronize its lifetime as the C contract does.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_release(encoder: *mut c_void) {
    refcounts::release(&mut Native, (!encoder.is_null()).then_some(encoder));
}

/// # Safety
/// A non-NULL encoder must be live and retained throughout the call; a
/// successful promotion transfers one strong reference to the caller.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_get_ref(encoder: *mut c_void) -> *mut c_void {
    refcounts::get_ref(&mut Native, (!encoder.is_null()).then_some(encoder))
        .unwrap_or(core::ptr::null_mut())
}

/// # Safety
/// A non-NULL weak handle must be a live control retained throughout the call;
/// a successful promotion transfers one strong reference to the caller.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_weak_encoder_get_encoder(weak: *mut c_void) -> *mut c_void {
    refcounts::get_encoder(&mut Native, (!weak.is_null()).then_some(weak))
        .unwrap_or(core::ptr::null_mut())
}
