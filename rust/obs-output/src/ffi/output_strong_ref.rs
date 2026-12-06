//! C ABI for `obs_output_release()` and `obs_output_get_ref()` (#6216) over
//! the unchanged private C control. No layout crosses the seam: the C adapter
//! (`libobs/obs-output-strong-ref-fields.c.h`) projects the context control,
//! keeps `obs_ref_release()`'s exact semantics, and calls the existing
//! `obs_output_destroy()`, `obs_weak_output_release()` and
//! `obs_weak_output_get_output()` symbols.
use crate::output_strong_ref::{self, Host};
use core::ffi::c_void;

unsafe extern "C" {
    fn obs_output_strong_ref_control(output: *mut c_void) -> *mut c_void;
    fn obs_output_strong_ref_release_strong(control: *mut c_void) -> bool;
    fn obs_output_strong_ref_destroy(output: *mut c_void);
    fn obs_output_strong_ref_release_weak(control: *mut c_void);
    fn obs_output_strong_ref_get_output(control: *mut c_void) -> *mut c_void;
}

struct Native;

impl Host for Native {
    type Output = *mut c_void;
    type Control = *mut c_void;

    fn control(&mut self, output: Self::Output) -> Self::Control {
        // SAFETY: the core only passes a live output; a live output owns its
        // control, as the original get_weak() assumes.
        unsafe { obs_output_strong_ref_control(output) }
    }

    fn release_strong(&mut self, control: Self::Control) -> bool {
        // SAFETY: the caller owns a strong reference, which keeps the control
        // and its counts alive across the decrement.
        unsafe { obs_output_strong_ref_release_strong(control) }
    }

    fn destroy(&mut self, output: Self::Output) {
        // SAFETY: the last strong owner destroys the output exactly once; it
        // may free the output, which is never read again afterwards.
        unsafe { obs_output_strong_ref_destroy(output) };
    }

    fn release_weak(&mut self, control: Self::Control) {
        // SAFETY: the output's own weak reference keeps the control alive
        // across destroy; this releases exactly that reference, as C does.
        unsafe { obs_output_strong_ref_release_weak(control) };
    }

    fn get_output(&mut self, control: Self::Control) -> Option<Self::Output> {
        // SAFETY: the caller's strong reference keeps the output, and so its
        // control, alive throughout the promotion.
        let output = unsafe { obs_output_strong_ref_get_output(control) };
        (!output.is_null()).then_some(output)
    }
}

/// # Safety
/// A non-NULL output is live and the caller owns one strong reference to it.
/// The final release destroys it, so callers synchronize its lifetime as the C
/// contract does.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_release(output: *mut c_void) {
    output_strong_ref::release(&mut Native, (!output.is_null()).then_some(output));
}

/// # Safety
/// A non-NULL output must be live and retained throughout the call; a
/// successful promotion transfers one strong reference to the caller.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_get_ref(output: *mut c_void) -> *mut c_void {
    output_strong_ref::get_ref(&mut Native, (!output.is_null()).then_some(output))
        .unwrap_or(core::ptr::null_mut())
}
