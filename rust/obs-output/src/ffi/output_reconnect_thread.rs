//! `reconnect_thread()` (hidden, #6944) over the real private C steps: the
//! retry delay, the waits on the stop event, the capture still ending, the
//! start, the reconnecting flag, the thread identity and flag, and the
//! detach, each behind a private adapter of the live
//! `libobs/obs-output-reconnect-thread-fields.c.h`. The thread runs it as
//! `obs_output_reconnect_thread_run()`, through that file's
//! `reconnect_thread()` start routine. The order is the safe core's
//! ([`crate::output_reconnect_thread`]).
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
    fn obs_output_reconnect_thread_is_current(output: *const Output) -> bool;
    fn obs_output_reconnect_thread_clear_thread_active(output: *mut Output);
    fn obs_output_reconnect_thread_detach_self();
}

/// The thread's output, live and non-NULL.
struct Live(*mut Output);

// SAFETY (every method): `output_reconnect()` creates the thread with a live
// output, which a stop joins (through `reconnect_thread_active`) before it
// goes; `obs_output_destroy()` stops the output first.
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
        unsafe { obs_output_reconnect_thread_actual_start(self.0) }
    }
    fn stop_requested(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_reconnect_thread_stop_requested(self.0) }
    }
    fn clear_reconnecting(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_reconnect_thread_clear_reconnecting(self.0) }
    }
    fn is_current_thread(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_reconnect_thread_is_current(self.0) }
    }
    fn clear_thread_active(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_reconnect_thread_clear_thread_active(self.0) }
    }
    fn detach_self(&mut self) {
        // SAFETY: no arguments; detaches the calling thread, which is this
        // reconnect thread.
        unsafe { obs_output_reconnect_thread_detach_self() }
    }
}

/// `static void *reconnect_thread(void *param)`, without the `NULL` the C
/// start routine returns.
///
/// # Safety
/// As for the C function: `output` is a live output whose reconnect thread
/// this is.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_reconnect_thread_run(output: *mut Output) {
    reconnect_thread(&mut Live(output));
}
