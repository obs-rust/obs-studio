//! `reconnect_thread()` (`libobs/obs-output-reconnect-thread.c.h`, #6944):
//! the thread `output_reconnect()` starts for each reconnect attempt.
//!
//! - It waits the retry delay on the stop event. When the wait times out it
//!   waits for a data capture still ending ([`wait_capture_end`], #6685),
//!   then starts the output again; a stop (the event set) or a failed wait
//!   skips the start.
//! - A stop clears `reconnecting`.
//! - `reconnect_thread_active` is cleared only while `reconnect_thread`
//!   still names this thread: a failed attempt may already have started the
//!   next one, whose flag it is then (#6503).
//! - The thread detaches itself, last, with a stop or without one: a stop
//!   waits for the flag and joins nothing (#7653).
//!
//! Each step goes through [`ReconnectThreadFields`] once, in the C's order.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

/// The step, in milliseconds, of the wait for a capture still ending.
pub const CAPTURE_END_STEP_MSEC: u32 = 10;

/// The steps of `reconnect_thread()` on one output, each call one step.
pub trait ReconnectThreadFields {
    /// Read `output->reconnect_retry_cur_msec`.
    fn retry_cur_msec(&mut self) -> u32;
    /// `os_event_timedwait(output->reconnect_stop_event, msec) ==
    /// ETIMEDOUT`.
    fn wait_timed_out(&mut self, msec: u32) -> bool;
    /// `data_capture_ending(output)`.
    fn capture_ending(&mut self) -> bool;
    /// `obs_output_actual_start(output)`, its result ignored.
    fn actual_start(&mut self);
    /// `os_event_try(output->reconnect_stop_event) != EAGAIN`.
    fn stop_requested(&mut self) -> bool;
    /// `os_atomic_set_bool(&output->reconnecting, false)`.
    fn clear_reconnecting(&mut self);
    /// `pthread_equal(output->reconnect_thread, pthread_self())`.
    fn is_current_thread(&mut self) -> bool;
    /// `output->reconnect_thread_active = false`.
    fn clear_thread_active(&mut self);
    /// `pthread_detach(pthread_self())`.
    fn detach_self(&mut self);
}

/// `reconnect_wait_capture_end(output)`: false when a stop came (or a wait
/// failed) while the capture was still ending.
pub fn wait_capture_end<F: ReconnectThreadFields + ?Sized>(output: &mut F) -> bool {
    while output.capture_ending() {
        if !output.wait_timed_out(CAPTURE_END_STEP_MSEC) {
            return false;
        }
    }
    true
}

/// `reconnect_thread(output)`.
pub fn reconnect_thread<F: ReconnectThreadFields + ?Sized>(output: &mut F) {
    let msec = output.retry_cur_msec();
    if output.wait_timed_out(msec) && wait_capture_end(output) {
        output.actual_start();
    }

    if output.stop_requested() {
        output.clear_reconnecting();
    }

    // A failed attempt may already have started the next thread, whose flag
    // this is then: clear it only for this one (#6503).
    if output.is_current_thread() {
        output.clear_thread_active();
    }

    // This thread itself, never the next one (#6503). Also after a stop,
    // which waits for the flag and joins nothing: a thread that left itself
    // to the stop's join was never released when the stop looked at the flag
    // after it was cleared (#7653).
    output.detach_self();
}
