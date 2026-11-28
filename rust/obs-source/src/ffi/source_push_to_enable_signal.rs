//! C ABI for `libobs/obs-source-push-to-enable-signal.c.h`:
//! `obs_source_push_to_enable_signal_changed()`, declared in
//! `obs-source-push-to-enable.h` without `EXPORT` (the private seam the
//! push-to enable setters reach through the function pointer of
//! `obs-source-push-to-enable-fields.c.h`), so the shim stays hidden
//! (`rust-hidden.d`).
//!
//! Runs the safe core ([`crate::push_to_enable_signal`]) over a fixed
//! calldata on a 128-byte stack buffer, as `calldata_init_fixed()` builds it,
//! filled through the Rust `calldata_set_data()` with the C widths of
//! `calldata_set_ptr()` and `calldata_set_bool()`, and emitted with
//! `signal_handler_signal()` on the source's `context.signals`, read through
//! the existing `obs-source-enabled-setter-fields.c.h` adapter.
//!
//! No intentional differences from C. Like the C, nothing checks the source:
//! the only callers already checked it with `obs_source_valid()`.

use core::ffi::{CStr, c_char, c_void};
use obs_callback::ffi::{
    calldata::{calldata, calldata_set_data},
    signal::{signal_handler, signal_handler_signal},
};

use crate::push_to_enable_signal::{self, Calldata};

unsafe extern "C" {
    fn obs_source_enabled_setter_signals(source: *mut c_void) -> *mut signal_handler;
}

/// The fixed calldata of one live source, and the signal it names.
struct Fixed<'a> {
    source: *mut c_void,
    signal: *const c_char,
    data: &'a mut calldata,
}

impl Calldata for Fixed<'_> {
    fn set_source(&mut self, name: &'static CStr) {
        // SAFETY: the calldata's fixed stack is live; the name is a static C
        // string and the value is the source pointer, at the C's width.
        unsafe {
            calldata_set_data(
                self.data,
                name.as_ptr(),
                (&raw const self.source).cast(),
                size_of::<*mut c_void>(),
            );
        }
    }
    fn set_bool(&mut self, name: &'static CStr, value: bool) {
        // SAFETY: as above, with a C `bool`.
        unsafe {
            calldata_set_data(
                self.data,
                name.as_ptr(),
                (&raw const value).cast(),
                size_of::<bool>(),
            );
        }
    }
    fn emit(&mut self) {
        // SAFETY: the source is live; its handler is read at the C's point,
        // the signal name is the caller's, and the fixed stack outlives the
        // synchronous dispatch. No reference to a source field spans it.
        unsafe {
            signal_handler_signal(
                obs_source_enabled_setter_signals(self.source),
                self.signal,
                self.data,
            );
        }
    }
}

/// `obs_source_push_to_enable_signal_changed(source, signal, enabled)`.
///
/// # Safety
/// `source` must be a live, non-null source for the call, including its
/// synchronous callbacks; `signal` is NULL or a NUL-terminated name that
/// lives for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_push_to_enable_signal_changed(
    source: *mut c_void,
    signal: *const c_char,
    enabled: bool,
) {
    let mut stack = [0_u8; 128];
    // calldata_init_fixed(): an empty fixed stack starts with its zero
    // size_t terminator.
    let mut data = calldata {
        stack: stack.as_mut_ptr(),
        size: size_of::<usize>(),
        capacity: stack.len(),
        fixed: true,
    };
    let mut fixed = Fixed {
        source,
        signal,
        data: &mut data,
    };
    push_to_enable_signal::signal_changed(&mut fixed, enabled);
}
