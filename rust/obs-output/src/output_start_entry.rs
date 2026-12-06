//! `obs_output_start()` (`libobs/obs-output-start-entry.c.h`, #6242).
//!
//! A NULL output stops at the `obs_output_valid()` diagnostic, and an output
//! without plugin data is refused. A start still in progress is refused
//! with a warning, unless a delay is active (`delay_active` is read only
//! while starting). A service output ([`service`](crate::output_start::service))
//! needs its service to be able to try to connect and then to initialize.
//! Then an output with a raw delay ([`delay_on`](crate::raw_audio::delay_on))
//! hands off to the delayed start; any other runs its start and, only when
//! that succeeds, sends the "starting" signal.
//!
//! Every read and write of the output goes through [`Output`], in the
//! original's order, so the private layout, the warning, the service, the
//! delayed and actual starts and the signal stay in C.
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
    /// `obs_output_delay_start(output)`.
    fn delay_start(&mut self) -> bool;
    /// `obs_output_actual_start(output)`.
    fn actual_start(&mut self) -> bool;
    /// `do_output_signal(output, "starting")`.
    fn signal_starting(&mut self);
}

/// `obs_output_start(output)`.
pub fn start<O: Output>(output: &mut O) -> bool {
    let _ = output;
    todo!("obs_output_start (#6242)")
}
