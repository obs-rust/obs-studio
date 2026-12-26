//! C ABI for `libobs/audio-monitoring/win32/wasapi-output-probe.c.h` (#6800,
//! unit B): how the Windows WASAPI audio monitor initialises its stream.
//!
//! The C file keeps the monitor and its host; the safe core in
//! [`crate::wasapi_probe`] owns the buffer's length and when a failure is
//! logged. One symbol is exported - [`wasapi_probe_initialize_stream()`], the
//! entry the C's `wasapi_monitor_initialize_stream()` trampolines into - and
//! hidden through `rust-hidden.d`; the steps it asks for are C functions of the
//! same file that nothing else calls. A probe is an opaque pointer here.
//!
//! Windows is the only host with that C, so the module is `#[cfg(windows)]`:
//! no other host links a shim whose steps it never defines.

use core::ffi::c_void;

use crate::wasapi_probe::{self, Host};

unsafe extern "C" {
    fn wasapi_probe_initialize_legacy(probe: *mut c_void, buffer_hns: i64) -> i32;
    fn wasapi_probe_is_retrying(probe: *const c_void) -> bool;
    fn wasapi_probe_log_failed(probe: *const c_void, hr: i32);
}

/// The C's `struct wasapi_probe`: this call's host and monitor.
struct Adapter {
    probe: *mut c_void,
}

impl Host for Adapter {
    fn initialize_legacy(&mut self, buffer_hns: i64) -> i32 {
        // SAFETY: this call's own probe, with its monitor's client and mix
        // format.
        unsafe { wasapi_probe_initialize_legacy(self.probe, buffer_hns) }
    }

    fn is_retrying(&mut self) -> bool {
        // SAFETY: this call's own probe, with its monitor.
        unsafe { wasapi_probe_is_retrying(self.probe) }
    }

    fn log_failed(&mut self, hr: i32) {
        // SAFETY: this call's own probe, with its monitor's source.
        unsafe { wasapi_probe_log_failed(self.probe, hr) };
    }
}

/// `wasapi_monitor_initialize_stream()`: one step of
/// `audio_monitor_init_wasapi()`. `probe` is the C's `struct wasapi_probe *`
/// for this call, which outlives the call.
///
/// # Safety
///
/// `probe` is a live `struct wasapi_probe *` whose `monitor` has a client and
/// whose `host` has a mix format, as the trampoline that builds it guarantees.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasapi_probe_initialize_stream(probe: *mut c_void) -> bool {
    wasapi_probe::initialize_stream(&mut Adapter { probe })
}
