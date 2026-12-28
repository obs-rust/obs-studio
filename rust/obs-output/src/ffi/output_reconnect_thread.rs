//! `reconnect_thread()` (#6944) over the real private C steps: the retry
//! delay, the waits on the stop event, the capture still ending, the start
//! and the reconnecting flag, each behind a private adapter of the live
//! `libobs/obs-output-reconnect-thread-fields.c.h`. The order is the safe
//! core's ([`crate::output_reconnect_thread`]), and
//! [`super::output_threads`] owns the thread that runs it.
use crate::output_reconnect_thread::{ReconnectThreadFields, reconnect_thread};
use core::ffi::c_void;

/// `struct obs_output`, opaque here.
type Output = c_void;

unsafe extern "C" {
    fn obs_output_reconnect_thread_retry_cur_msec(output: *const Output) -> u32;
    fn obs_output_reconnect_thread_wait_timed_out(output: *mut Output, msec: u32) -> bool;
    fn obs_output_reconnect_thread_capture_ending(output: *const Output) -> bool;
    fn obs_output_reconnect_thread_actual_start(output: *mut Output);
    fn obs_output_reconnect_thread_stop_requested(output: *mut Output) -> bool;
    fn obs_output_reconnect_thread_clear_reconnecting(output: *mut Output);
}

/// The thread's output, live and non-NULL.
struct Live(*mut Output);

// SAFETY (every method): `output_reconnect()` creates the thread with a live
// output; `obs_output_destroy()` joins the thread before it frees the output.
impl ReconnectThreadFields for Live {
    fn retry_cur_msec(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_output_reconnect_thread_retry_cur_msec(self.0) }
    }
    fn wait_timed_out(&mut self, msec: u32) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_reconnect_thread_wait_timed_out(self.0, msec) }
    }
    fn capture_ending(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_reconnect_thread_capture_ending(self.0) }
    }
    fn actual_start(&mut self) {
        // SAFETY: see the impl.
        let start = || unsafe { obs_output_reconnect_thread_actual_start(self.0) };
        // SAFETY: see the impl.
        unsafe { super::output_threads::attempt_start(self.0, start) }
    }
    fn stop_requested(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_reconnect_thread_stop_requested(self.0) }
    }
    fn clear_reconnecting(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_reconnect_thread_clear_reconnecting(self.0) }
    }
}

/// `static void *reconnect_thread(void *param)`, without its end: the flag
/// and the detach.
///
/// # Safety
/// As for the C function: `output` is a live output whose reconnect thread
/// this is.
pub unsafe fn run_attempt(output: *mut Output) {
    reconnect_thread(&mut Live(output));
}
