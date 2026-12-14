//! `stop_params_init()`, `signal_stop_params()` and `signal_stop()`
//! (`libobs/obs-output-stop-signal.c.h`, #6825): the "stop" signal an output
//! sends when it stops (`obs_output_actual_stop()`, `signal_stop()`) or when
//! its data capture ends (`obs_output_end_data_capture_internal()` and
//! `end_data_capture_thread()`, the two halves around their own work).
//!
//! - `stop_params_init()`: copies the last error first (`dup_last_error()`,
//!   #2086: the signal can be sent after a thread that frees the output's
//!   error has started), initializes the calldata, sets `last_error` from the
//!   copy and frees the copy, then sets `code` (`output->stop_code`, the
//!   `int` widened to the calldata's `long long`) and `output`, in that order.
//! - `signal_stop_params()`: sends "stop" once on the output's own handler,
//!   then frees the calldata.
//! - `signal_stop()`: the two in a row on the caller's calldata (the C's
//!   local).
//!
//! Each step goes through [`StopSignalFields`] once, in the C's order. The
//! calldata, the copy, the handler and the code stay behind it. Nothing comes
//! from outside OBS: the error is the plugin's or an encoder's own text,
//! copied as it is.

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

/// The steps of the three functions on one output, each call one step.
pub trait StopSignalFields {
    /// `struct calldata`, the stop parameters.
    type Params;
    /// The copy `dup_last_error()` returns (NULL included), freed once.
    type LastError;
    /// `dup_last_error(output)`.
    fn dup_last_error(&mut self) -> Self::LastError;
    /// `calldata_init(params)`.
    fn init(&mut self, params: &mut Self::Params);
    /// `calldata_set_string(params, "last_error", last_error)`.
    fn set_last_error(&mut self, params: &mut Self::Params, last_error: &Self::LastError);
    /// `bfree(last_error)`.
    fn free_last_error(&mut self, last_error: Self::LastError);
    /// Read `output->stop_code`.
    fn stop_code(&mut self) -> i32;
    /// `calldata_set_int(params, "code", code)`.
    fn set_code(&mut self, params: &mut Self::Params, code: i64);
    /// `calldata_set_ptr(params, "output", output)`.
    fn set_output(&mut self, params: &mut Self::Params);
    /// `signal_handler_signal(output->context.signals, "stop", params)`.
    fn send(&mut self, params: &mut Self::Params);
    /// `calldata_free(params)`.
    fn free(&mut self, params: &mut Self::Params);
}

/// `stop_params_init(output, params)`.
pub fn stop_params_init<F: StopSignalFields + ?Sized>(output: &mut F, params: &mut F::Params) {
    let last_error = output.dup_last_error();
    output.init(params);
    output.set_last_error(params, &last_error);
    output.free_last_error(last_error);
    let code = output.stop_code();
    output.set_code(params, i64::from(code));
    output.set_output(params);
}

/// `signal_stop_params(output, params)`.
pub fn signal_stop_params<F: StopSignalFields + ?Sized>(output: &mut F, params: &mut F::Params) {
    output.send(params);
    output.free(params);
}

/// `signal_stop(output)`, on `params`, the C's uninitialized local.
pub fn signal_stop<F: StopSignalFields + ?Sized>(output: &mut F, params: &mut F::Params) {
    stop_params_init(output, params);
    signal_stop_params(output, params);
}
