//! `obs_output_force_stop()` (`libobs/obs-output-force-stop.c.h`, #6221).
//!
//! A NULL output stops at the `obs_output_valid()` diagnostic. Otherwise,
//! when no stop is in progress, the stop code is cleared and then the
//! "stopping" signal sent; either way the output's stop runs, forced, with
//! timestamp 0 (`obs_output_stop()` passes the current time).
//!
//! Every read and write of the output goes through [`Output`], in the
//! original's order, so the private layout, the signal and the stop itself
//! stay in C.
use core::ffi::CStr;

/// `obs_output_force_stop`: the name its NULL check logs.
pub const FORCE_STOP: &CStr = c"obs_output_force_stop";

/// One output, as `obs_output_force_stop()` sees it.
pub trait Output {
    /// `obs_output_valid(output, func)`: false, after its debug log, for a
    /// NULL output.
    fn valid(&mut self, func: &'static CStr) -> bool;
    /// `stopping(output)`: a stop is in progress (the stopping event is
    /// unsignaled).
    fn stopping(&mut self) -> bool;
    /// `output->stop_code = 0`.
    fn clear_stop_code(&mut self);
    /// `do_output_signal(output, "stopping")`.
    fn signal_stopping(&mut self);
    /// `obs_output_actual_stop(output, force, ts)`.
    fn actual_stop(&mut self, force: bool, ts: u64);
}

/// `obs_output_force_stop(output)`.
pub fn force_stop<O: Output>(output: &mut O) {
    if !output.valid(FORCE_STOP) {
        return;
    }
    if !output.stopping() {
        output.clear_stop_code();
        output.signal_stopping();
    }
    output.actual_stop(true, 0);
}
