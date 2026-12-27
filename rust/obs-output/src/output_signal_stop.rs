//! `obs_output_signal_stop()` (`libobs/obs-output-signal-stop.c.h`, #6244).
//!
//! A NULL output stops at the `obs_output_valid()` diagnostic. Otherwise the
//! code is stored as the stop code, and the output either reconnects or
//! stops:
//!
//! - It reconnects when reconnecting is on ([`active`]), the reconnect
//!   callback, if any, agrees (asked only while reconnecting is on), and
//!   then [`can`] says the code reconnects (`reconnecting` is loaded after
//!   the callback). The reconnecting state from before is kept for the
//!   reconnect; an active delay gets one more restart reference; while the
//!   delay is active ([`hold_first`], #5722) the output is marked
//!   reconnecting before the capture ends; a first reconnect is announced
//!   to the stop record (#8048); the capture then ends without the
//!   "stop" signal and the reconnect starts.
//! - Otherwise both delay flags are cleared while the delay is active,
//!   reconnecting is cleared while set, and the capture ends with the
//!   "stop" signal.
//!
//! Every read and write of the output goes through [`Output`], in the
//! original's order, so the private layout, the callback, the atomics, the
//! capture end and the reconnect stay in C.
use crate::output_reconnect::{active, can, hold_first};
use core::ffi::CStr;

/// `obs_output_signal_stop`: the name its NULL check logs.
pub const SIGNAL_STOP: &CStr = c"obs_output_signal_stop";

/// One output, as `obs_output_signal_stop()` sees it.
pub trait Output {
    /// `obs_output_valid(output, func)`: false, after its debug log, for a
    /// NULL output.
    fn valid(&mut self, func: &'static CStr) -> bool;
    /// `output->stop_code = code`.
    fn set_stop_code(&mut self, code: i32);
    /// `output->reconnect_retry_max`.
    fn reconnect_retry_max(&mut self) -> i32;
    /// `check_reconnect_cb(output, code)`: true with no reconnect
    /// callback, else the callback's answer.
    fn check_reconnect_cb(&mut self, code: i32) -> bool;
    /// `reconnecting(output)`: the loaded `reconnecting` atomic.
    fn reconnecting(&mut self) -> bool;
    /// `delay_active(output)`: the loaded `delay_active` atomic.
    fn delay_active(&mut self) -> bool;
    /// `os_atomic_inc_long(&output->delay_restart_refs)`.
    fn add_delay_restart_ref(&mut self);
    /// `os_atomic_set_bool(&output->reconnecting, value)`.
    fn set_reconnecting(&mut self, value: bool);
    /// A first reconnect is coming: a stop from here until
    /// [`Self::reconnect`] looks is that reconnect's to see (#8048).
    fn reconnect_coming(&mut self);
    /// `obs_output_end_data_capture_internal(output, false)`: the capture
    /// ends without the "stop" signal.
    fn end_capture_for_reconnect(&mut self);
    /// `output_reconnect(output, was_reconnecting)`.
    fn reconnect(&mut self, was_reconnecting: bool);
    /// `delay_capturing`, then `delay_active`, set false.
    fn clear_delay(&mut self);
    /// `obs_output_end_data_capture(output)`: the capture ends with the
    /// "stop" signal.
    fn end_data_capture(&mut self);
}

/// `can_reconnect(output, code)`.
fn can_reconnect<O: Output>(output: &mut O, code: i32) -> bool {
    let reconnect_active = active(output.reconnect_retry_max());
    if reconnect_active && !output.check_reconnect_cb(code) {
        return false;
    }
    can(output.reconnecting(), reconnect_active, code)
}

/// `obs_output_signal_stop(output, code)`.
pub fn signal_stop<O: Output>(output: &mut O, code: i32) {
    if !output.valid(SIGNAL_STOP) {
        return;
    }

    output.set_stop_code(code);

    if can_reconnect(output, code) {
        let was_reconnecting = output.reconnecting();
        if output.delay_active() {
            output.add_delay_restart_ref();
        }
        // Reconnecting before the capture ends, or a delayed packet that
        // comes due in between is released instead of held (#5722).
        if hold_first(output.delay_active()) {
            output.set_reconnecting(true);
        }
        // A stop between the capture end and the reconnect finds the output
        // neither active nor reconnecting: the reconnect is to see it (#8048).
        if !was_reconnecting {
            output.reconnect_coming();
        }
        output.end_capture_for_reconnect();
        output.reconnect(was_reconnecting);
    } else {
        // A set delay_capturing would make the next delayed start skip its
        // "start" signal; the capture end clears it only while the delay is
        // active, so both are cleared here, as a stop does.
        if output.delay_active() {
            output.clear_delay();
        }
        if output.reconnecting() {
            output.set_reconnecting(false);
        }
        output.end_data_capture();
    }
}
