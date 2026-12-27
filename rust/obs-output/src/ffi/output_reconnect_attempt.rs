//! `output_reconnect()` (hidden, #6928) over the real private C steps: the
//! stop event, the reconnect fields and flag, the stop code, the delay flag,
//! the capture end, the thread's log lines, and the "reconnect" signal, each
//! behind a private adapter of the live
//! `libobs/obs-output-reconnect-attempt-fields.c.h`; the thread is
//! [`super::output_threads`]'s. libobs reaches it as
//! `obs_output_reconnect_attempt()`, through that file's forwarder, which
//! `obs_output_signal_stop()` calls. The order is the safe core's
//! ([`crate::output_reconnect_attempt`]).
use super::output_actual_stop::begin_reconnect;
use super::output_threads::start_attempt;
use crate::output_reconnect_attempt::{ReconnectAttemptFields, output_reconnect};
use core::ffi::c_void;

/// `struct obs_output`, opaque here.
type Output = c_void;

unsafe extern "C" {
    fn obs_output_reconnect_attempt_stop_requested(output: *mut Output) -> bool;
    fn obs_output_reconnect_attempt_set_reconnecting(output: *mut Output, value: bool);
    fn obs_output_reconnect_attempt_retry_sec(output: *const Output) -> i32;
    fn obs_output_reconnect_attempt_retry_max(output: *const Output) -> i32;
    fn obs_output_reconnect_attempt_retry_exp(output: *const Output) -> f32;
    fn obs_output_reconnect_attempt_retries(output: *const Output) -> i32;
    fn obs_output_reconnect_attempt_set_retries(output: *mut Output, retries: i32);
    fn obs_output_reconnect_attempt_retry_cur_msec(output: *const Output) -> u32;
    fn obs_output_reconnect_attempt_set_retry_cur_msec(output: *mut Output, msec: u32);
    fn obs_output_reconnect_attempt_set_stop_code(output: *mut Output, code: i32);
    fn obs_output_reconnect_attempt_delay_active(output: *const Output) -> bool;
    fn obs_output_reconnect_attempt_clear_delay_active(output: *mut Output);
    fn obs_output_reconnect_attempt_end_data_capture(output: *mut Output);
    fn obs_output_reconnect_attempt_reset_stop_event(output: *mut Output);
    fn obs_output_reconnect_attempt_log_create_failed();
    fn obs_output_reconnect_attempt_log_reconnecting(output: *mut Output, msec: u32);
    fn obs_output_reconnect_attempt_signal_reconnect(output: *mut Output, msec: u32);
}

/// The caller's output, live and non-NULL, and what starts its thread.
struct Live<S>(*mut Output, S);

// SAFETY (every method): `obs_output_signal_stop()`, the only caller, passes
// a live output it holds through the call, with its stop event created.
impl<S: FnMut() -> bool> ReconnectAttemptFields for Live<S> {
    fn stop_requested(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_reconnect_attempt_stop_requested(self.0) }
    }
    fn set_reconnecting(&mut self, value: bool) {
        // SAFETY: see the impl.
        unsafe { obs_output_reconnect_attempt_set_reconnecting(self.0, value) }
    }
    fn retry_sec(&mut self) -> i32 {
        // SAFETY: see the impl.
        unsafe { obs_output_reconnect_attempt_retry_sec(self.0) }
    }
    fn retry_max(&mut self) -> i32 {
        // SAFETY: see the impl.
        unsafe { obs_output_reconnect_attempt_retry_max(self.0) }
    }
    fn retry_exp(&mut self) -> f32 {
        // SAFETY: see the impl.
        unsafe { obs_output_reconnect_attempt_retry_exp(self.0) }
    }
    fn retries(&mut self) -> i32 {
        // SAFETY: see the impl.
        unsafe { obs_output_reconnect_attempt_retries(self.0) }
    }
    fn set_retries(&mut self, retries: i32) {
        // SAFETY: see the impl.
        unsafe { obs_output_reconnect_attempt_set_retries(self.0, retries) }
    }
    fn retry_cur_msec(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_output_reconnect_attempt_retry_cur_msec(self.0) }
    }
    fn set_retry_cur_msec(&mut self, msec: u32) {
        // SAFETY: see the impl.
        unsafe { obs_output_reconnect_attempt_set_retry_cur_msec(self.0, msec) }
    }
    fn set_stop_code(&mut self, code: i32) {
        // SAFETY: see the impl; the reason lives as long as the output
        // (#7884).
        match unsafe { crate::ffi::output_threads::stop_code(self.0.cast()) } {
            Some((reason, mut field)) => reason.store(&mut field, code),
            // SAFETY: see the impl.
            None => unsafe { obs_output_reconnect_attempt_set_stop_code(self.0, code) },
        }
    }
    fn set_reconnect_stop_code(&mut self, code: i32) {
        // SAFETY: see the impl; the reason lives as long as the output
        // (#7884).
        match unsafe { crate::ffi::output_threads::stop_code(self.0.cast()) } {
            Some((reason, mut field)) => reason.reconnect(&mut field, code),
            // SAFETY: see the impl.
            None => unsafe { obs_output_reconnect_attempt_set_stop_code(self.0, code) },
        }
    }
    fn delay_active(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_reconnect_attempt_delay_active(self.0) }
    }
    fn clear_delay_active(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_reconnect_attempt_clear_delay_active(self.0) }
    }
    fn end_data_capture(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_reconnect_attempt_end_data_capture(self.0) }
    }
    fn begin(&mut self) -> bool {
        let output = self.0;
        // SAFETY: see the impl.
        let begin = || unsafe {
            obs_output_reconnect_attempt_set_reconnecting(output, true);
            obs_output_reconnect_attempt_reset_stop_event(output);
        };
        // SAFETY: see the impl.
        unsafe { begin_reconnect(output, begin) }
    }
    fn start_thread(&mut self) -> bool {
        (self.1)()
    }
    fn log_create_failed(&mut self) {
        // SAFETY: no arguments.
        unsafe { obs_output_reconnect_attempt_log_create_failed() }
    }
    fn log_reconnecting(&mut self, msec: u32) {
        // SAFETY: see the impl.
        unsafe { obs_output_reconnect_attempt_log_reconnecting(self.0, msec) }
    }
    fn signal_reconnect(&mut self, msec: u32) {
        // SAFETY: see the impl.
        unsafe { obs_output_reconnect_attempt_signal_reconnect(self.0, msec) }
    }
}

/// `static void output_reconnect(struct obs_output *output, bool
/// was_reconnecting)`.
///
/// # Safety
/// As for the C function: `output` is a live output.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_reconnect_attempt(output: *mut Output, was_reconnecting: bool) {
    // SAFETY: the caller's.
    let _using = unsafe { super::output_threads::call(output) };
    // SAFETY: the output is the caller's live one.
    let start_thread = || unsafe { start_attempt(output) };
    // SAFETY: as above.
    unsafe { attempt_with(output, was_reconnecting, start_thread) };
}

/// [`obs_output_reconnect_attempt`] with another way to start the thread, for
/// the parity test.
///
/// # Safety
/// `output` is a live output.
pub unsafe fn attempt_with(
    output: *mut Output,
    was_reconnecting: bool,
    start_thread: impl FnMut() -> bool,
) {
    output_reconnect(&mut Live(output, start_thread), was_reconnecting);
}
