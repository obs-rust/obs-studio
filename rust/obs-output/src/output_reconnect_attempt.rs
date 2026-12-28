//! `output_reconnect()` (`libobs/obs-output-reconnect-attempt.c.h`, #6928):
//! the reconnect attempt `obs_output_signal_stop()` starts when an output
//! disconnects and may reconnect.
//!
//! - A stop asked for while reconnecting (`was_reconnecting` and the stop
//!   event set) clears `reconnecting` and does nothing else.
//! - A first attempt (not `was_reconnecting`) sets the first delay
//!   ([`first_delay`]) and zeroes the retry count.
//! - Past the retry limit ([`give_up`]) the stop code is
//!   [`OBS_OUTPUT_DISCONNECTED`], `reconnecting` and an active
//!   `delay_active` are cleared and the data capture ends.
//! - Otherwise a first attempt sets `reconnecting` and resets the stop
//!   event; the delay grows from the second retry on ([`grows`],
//!   [`next_delay`]); the retry count goes up; the stop code is
//!   [`OBS_OUTPUT_DISCONNECTED`]; the delay is read, then
//!   `reconnect_thread_active` is set, both before the thread is created
//!   (#6503). A thread that fails to start logs a warning and clears the
//!   flag and `reconnecting`; a started one logs the "Reconnecting in" line
//!   and sends "reconnect", both with the delay read before it started: its
//!   next attempt can grow the output's delay at any time (#7014).
//!
//! Intentional difference from the C (#7880): a first attempt of an output that
//! was told to stop since its start is given up ([`begin`]): it clears
//! `reconnecting` and starts no thread. The C reconnected, and the output
//! started again after the stop.
//!
//! [`begin`]: ReconnectAttemptFields::begin
//!
//! Each step goes through [`ReconnectAttemptFields`] once, in the C's order.
//! Nothing comes from outside OBS: the settings are the frontend's.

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

pub use crate::output_reconnect::{
    OBS_OUTPUT_DISCONNECTED, first_delay, give_up, grows, next_delay,
};

/// The steps of `output_reconnect()` on one output, each call one step.
pub trait ReconnectAttemptFields {
    /// `os_event_try(output->reconnect_stop_event) != EAGAIN`.
    fn stop_requested(&mut self) -> bool;
    /// `os_atomic_set_bool(&output->reconnecting, value)`.
    fn set_reconnecting(&mut self, value: bool);
    /// Read `output->reconnect_retry_sec`.
    fn retry_sec(&mut self) -> i32;
    /// Read `output->reconnect_retry_max`.
    fn retry_max(&mut self) -> i32;
    /// Read `output->reconnect_retry_exp`.
    fn retry_exp(&mut self) -> f32;
    /// Read `output->reconnect_retries`.
    fn retries(&mut self) -> i32;
    /// `output->reconnect_retries = retries`.
    fn set_retries(&mut self, retries: i32);
    /// Read `output->reconnect_retry_cur_msec`.
    fn retry_cur_msec(&mut self) -> u32;
    /// `output->reconnect_retry_cur_msec = msec`.
    fn set_retry_cur_msec(&mut self, msec: u32);
    /// `output->stop_code = code`.
    fn set_stop_code(&mut self, code: i32);
    /// `output->stop_code = code` as a reconnect starts: the code the plugin
    /// stored went to the reconnect, not to a "stop" (#7884).
    fn set_reconnect_stop_code(&mut self, code: i32) {
        self.set_stop_code(code);
    }
    /// `delay_active(output)`.
    fn delay_active(&mut self) -> bool;
    /// `os_atomic_set_bool(&output->delay_active, false)`.
    fn clear_delay_active(&mut self);
    /// `obs_output_end_data_capture(output)`.
    fn end_data_capture(&mut self);
    /// `os_atomic_set_bool(&output->reconnecting, true)`, then
    /// `os_event_reset(output->reconnect_stop_event)`. False, with neither
    /// done, when a stop came before (#7880); its "stop" is seen to.
    fn begin(&mut self) -> bool;
    /// `pthread_create(&output->reconnect_thread, NULL, &reconnect_thread,
    /// output) == 0`, with `reconnect_thread_active` set before the thread
    /// exists (#6503) and clear again when it could not be created. The
    /// thread's owner does both ([`crate::output_threads`], #7705).
    fn start_thread(&mut self) -> bool;
    /// The "Failed to create reconnect thread" warning.
    fn log_create_failed(&mut self);
    /// The "Reconnecting in" line, with the delay `msec`.
    fn log_reconnecting(&mut self, msec: u32);
    /// `signal_reconnect(output, msec)`.
    fn signal_reconnect(&mut self, msec: u32);
}

/// `output_reconnect(output, was_reconnecting)`.
pub fn output_reconnect<F: ReconnectAttemptFields + ?Sized>(
    output: &mut F,
    was_reconnecting: bool,
) {
    if was_reconnecting && output.stop_requested() {
        output.set_reconnecting(false);
        return;
    }

    if !was_reconnecting {
        let msec = first_delay(output.retry_sec());
        output.set_retry_cur_msec(msec);
        output.set_retries(0);
    }

    let retries = output.retries();
    if give_up(retries, output.retry_max()) {
        output.set_stop_code(OBS_OUTPUT_DISCONNECTED);
        output.set_reconnecting(false);
        if output.delay_active() {
            output.clear_delay_active();
        }
        output.end_data_capture();
        return;
    }

    if !was_reconnecting && !output.begin() {
        // An active delay set it before the capture ended (#5722).
        output.set_reconnecting(false);
        return;
    }

    if grows(retries) {
        let msec = next_delay(output.retry_cur_msec(), output.retry_exp());
        output.set_retry_cur_msec(msec);
    }

    // `give_up()` stopped at `retry_max`, so `retries` is below `i32::MAX`.
    output.set_retries(retries.wrapping_add(1));

    output.set_reconnect_stop_code(OBS_OUTPUT_DISCONNECTED);
    // Read before the thread exists: its next attempt can grow the delay
    // before the line and the signal go out (#7014).
    let msec = output.retry_cur_msec();
    if output.start_thread() {
        output.log_reconnecting(msec);
        output.signal_reconnect(msec);
    } else {
        output.log_create_failed();
        output.set_reconnecting(false);
    }
}
