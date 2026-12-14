//! `signal_reconnect()` (hidden, #6797) over the real private C steps: the
//! output's current reconnect delay and the "reconnect" signal, each behind a
//! private adapter of the live `libobs/obs-output-signal-reconnect-fields.c.h`.
//! libobs reaches it as `obs_output_signal_reconnect()`, through that file's
//! inline forwarder, which `output_reconnect()` calls. The timeout is the safe
//! core's ([`crate::output_signal_reconnect::signal_reconnect`]).
use crate::output_signal_reconnect::{SignalReconnectFields, signal_reconnect};
use core::ffi::{c_longlong, c_void};

/// `struct obs_output`, opaque here.
type Output = c_void;

unsafe extern "C" {
    fn obs_output_signal_reconnect_retry_cur_msec(output: *const Output) -> u32;
    fn obs_output_signal_reconnect_send(output: *mut Output, timeout_sec: c_longlong);
}

/// The caller's output, live and non-NULL.
struct Live(*mut Output);

// SAFETY (every method): `output_reconnect()`, the only caller, passes the
// live output whose reconnect thread it has just started; the output is not
// destroyed before that thread is joined.
impl SignalReconnectFields for Live {
    fn retry_cur_msec(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_output_signal_reconnect_retry_cur_msec(self.0) }
    }
    fn send(&mut self, timeout_sec: i64) {
        // SAFETY: see the impl.
        unsafe { obs_output_signal_reconnect_send(self.0, timeout_sec) }
    }
}

/// `static inline void signal_reconnect(struct obs_output *output)`.
///
/// # Safety
/// As for the C function: `output` is a live output.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_signal_reconnect(output: *mut Output) {
    signal_reconnect(&mut Live(output));
}
