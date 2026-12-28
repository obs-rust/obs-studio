//! `obs_output_stop()` (`libobs/obs-output-stop-entry.c.h`, #6239).
//!
//! A NULL output stops at the `obs_output_valid()` diagnostic, and an output
//! without plugin data is refused. An output that is neither active nor
//! reconnecting is left alone, unless the reconnect that its dropped
//! connection starts is still to come, or a reconnect began or succeeded
//! between the reads (#8048, an intentional difference from the C, which loses the stop
//! in both cases). A reconnecting output goes to
//! `obs_output_force_stop()`. Otherwise an encoded output
//! ([`encoded`](crate::output_stop::encoded)) with a running delay
//! ([`delay_on`](crate::output_stop::delay_on)) starts the delayed stop,
//! and any other output, when no stop is already in progress, sends the
//! "stopping" signal and then runs its stop, not forced, with the current
//! time.
//!
//! Every read and write of the output goes through [`Output`], in the
//! original's order, so the private layout, the forced and delayed stops,
//! the signal and the stop itself stay in C.
use crate::output_stop::{delay_on, encoded};
use core::ffi::CStr;

/// `obs_output_stop`: the name its NULL check logs.
pub const STOP: &CStr = c"obs_output_stop";

/// One output, as `obs_output_stop()` sees it.
pub trait Output {
    /// `obs_output_valid(output, func)`: false, after its debug log, for a
    /// NULL output.
    fn valid(&mut self, func: &'static CStr) -> bool;
    /// `output->context.data` is not NULL.
    fn has_data(&mut self) -> bool;
    /// `active(output)`: the loaded `active` atomic.
    fn active(&mut self) -> bool;
    /// `reconnecting(output)`: the loaded `reconnecting` atomic.
    fn reconnecting(&mut self) -> bool;
    /// The output is neither active nor reconnecting: true when that is
    /// because its capture is ending for a first reconnect, which then sees
    /// this stop and does not start (#8048).
    fn stop_before_reconnect(&mut self) -> bool;
    /// `obs_output_force_stop(output)`.
    fn force_stop(&mut self);
    /// `output->info.flags`.
    fn flags(&mut self) -> u32;
    /// `output->active_delay_ns`.
    fn active_delay_ns(&mut self) -> u64;
    /// `obs_output_delay_stop(output)`.
    fn delay_stop(&mut self);
    /// `stopping(output)`: a stop is in progress (the stopping event is
    /// unsignaled).
    fn stopping(&mut self) -> bool;
    /// `do_output_signal(output, "stopping")`.
    fn signal_stopping(&mut self);
    /// `os_gettime_ns()`.
    fn now(&mut self) -> u64;
    /// `obs_output_actual_stop(output, force, ts)`.
    fn actual_stop(&mut self, force: bool, ts: u64);
}

/// `obs_output_stop(output)`.
pub fn stop<O: Output>(output: &mut O) {
    if !output.valid(STOP) {
        return;
    }
    if !output.has_data() {
        return;
    }
    // A reconnect that succeeds sets `active` before it clears
    // `reconnecting`: `active` read again after both is true then (#8048).
    let idle = !output.active() && !output.reconnecting() && !output.active();
    // A dropped connection ends the capture before its first reconnect marks
    // the output as reconnecting: that reconnect takes the stop, or it
    // looked first and the output is reconnecting now, or it has succeeded
    // since and the output is active again (#8048). The reconnect is marked
    // in the same step that it looks, and a success sets `active` before it
    // clears `reconnecting`, so `reconnecting` read before `active` misses
    // neither.
    if idle && (output.stop_before_reconnect() || (!output.reconnecting() && !output.active())) {
        return;
    }
    if output.reconnecting() {
        output.force_stop();
        return;
    }

    let flags = output.flags();
    if encoded(flags) && delay_on(output.active_delay_ns()) {
        output.delay_stop();
    } else if !output.stopping() {
        output.signal_stopping();
        let ts = output.now();
        output.actual_stop(false, ts);
    }
}
