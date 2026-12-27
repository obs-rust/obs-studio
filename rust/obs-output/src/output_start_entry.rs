//! `obs_output_start()` (`libobs/obs-output-start-entry.c.h`, #6242).
//!
//! A NULL output stops at the `obs_output_valid()` diagnostic, and an output
//! without plugin data is refused. The core's recursive video reset lock is
//! then taken and held across the remaining gates and the start, so a video
//! reset cannot free the video meanwhile (#8049). A start still in progress
//! is refused with a warning, unless a delay is active (`delay_active` is
//! read only while starting). A service output
//! ([`service`](crate::output_start::service)) needs its service to be able
//! to try to connect and then to initialize. Then an output with a raw delay
//! ([`delay_on`](crate::raw_audio::delay_on)) hands off to the delayed start;
//! any other runs its start and, only when that succeeds, sends the
//! "starting" signal.
//!
//! Every read and write of the output goes through [`Output`], in the
//! original's order, so the private layout, the warning, the service, the
//! delayed and actual starts, the reset lock entries and the signal stay in C.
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
    /// `obs_video_reset_lock()`: held across the gates and the start so a
    /// video reset cannot pass its checks and free the video meanwhile.
    fn reset_lock(&mut self);
    /// `obs_video_reset_unlock()`.
    fn reset_unlock(&mut self);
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
    /// `obs_output_delay_start(output)`.
    fn delay_start(&mut self) -> bool;
    /// `obs_output_actual_start(output)`.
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

    // A video reset could otherwise pass its gates after the checks above
    // and free the video this start is about to use.
    output.reset_lock();
    let started = start_locked(output);
    output.reset_unlock();
    started
}

/// The start itself, with the reset lock held.
fn start_locked<O: Output>(output: &mut O) -> bool {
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

    let delay_sec = output.delay_sec();
    if delay_on(delay_sec) {
        output.delay_start()
    } else if output.actual_start() {
        output.signal_starting();
        true
    } else {
        false
    }
}
