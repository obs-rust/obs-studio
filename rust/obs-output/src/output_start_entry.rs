//! `obs_output_start()` (`libobs/obs-output-start-entry.c.h`, #6242).
//!
//! A NULL output stops at the `obs_output_valid()` diagnostic, and an output
//! without plugin data is refused. A start still in progress is refused with
//! a warning, unless a delay is active (`delay_active` is read only while
//! starting). A service output ([`service`](crate::output_start::service))
//! needs its service to be able to try to connect and then to initialize.
//! Then an output with a raw delay ([`delay_on`](crate::raw_audio::delay_on))
//! hands off to the checked delayed start; any other runs the checked actual
//! start and, only when that succeeds, sends the "starting" signal.
//!
//! This entry holds no video reset lock: each checked start takes the lock
//! only for admission, publishing `starting` before plugin work, joins and
//! graphics acquisition, and revalidates the gates under it (#8092). A
//! video reset that runs after the gates here sees `starting` once the
//! checked start has published it, and refuses.
//!
//! Every read and write of the output goes through [`Output`], in the
//! original's order, so the private layout, the warning, the service, the
//! delayed and actual starts and the signal stay in C.
use crate::output_start::service;
use crate::raw_audio::delay_on;
use core::ffi::CStr;

/// `obs_output_start`: the name its NULL check logs.
pub const START: &CStr = c"obs_output_start";

/// One output, as `obs_output_start()` sees it.
pub trait Output {
    /// `obs_output_valid(output, func)`: false, after its debug log, for a
    /// NULL output.
    fn valid(&mut self, func: &'static CStr) -> bool;
    /// `output->context.data` is not NULL.
    fn has_data(&mut self) -> bool;
    /// The loaded `starting` atomic.
    fn starting(&mut self) -> bool;
    /// `delay_active(output)`: the loaded `delay_active` atomic.
    fn delay_active(&mut self) -> bool;
    /// The "Output '%s' is already starting" warning.
    fn warn_already_starting(&mut self);
    /// `output->info.flags`.
    fn flags(&mut self) -> u32;
    /// `obs_service_can_try_to_connect(output->service)`.
    fn service_can_try_to_connect(&mut self) -> bool;
    /// `obs_service_initialize(output->service, output)`.
    fn service_initialize(&mut self) -> bool;
    /// `output->delay_sec`.
    fn delay_sec(&mut self) -> u32;
    /// `obs_output_delay_start_checked(output)`: acquires the reset lock only
    /// for admission and publishes `starting` before plugin work (#8092).
    fn delay_start(&mut self) -> bool;
    /// `obs_output_actual_start_checked(output)`: waits for a prior stop
    /// outside the reset lock, then revalidates the starting gate under it
    /// and publishes `starting` before plugin work (#8092).
    fn actual_start(&mut self) -> bool;
    /// `do_output_signal(output, "starting")`.
    fn signal_starting(&mut self);
}

/// `obs_output_start(output)`.
pub fn start<O: Output>(output: &mut O) -> bool {
    if !output.valid(START) {
        return false;
    }
    if !output.has_data() {
        return false;
    }

    // A start still in progress would run the plugin's start on data the
    // first start is still using; a delayed output handles its own
    // restarts.
    if output.starting() && !output.delay_active() {
        output.warn_already_starting();
        return false;
    }

    let flags = output.flags();
    if service(flags) && !(output.service_can_try_to_connect() && output.service_initialize()) {
        return false;
    }

    if delay_on(output.delay_sec()) {
        return output.delay_start();
    }

    if output.actual_start() {
        output.signal_starting();
        true
    } else {
        false
    }
}
