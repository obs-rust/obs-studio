//! `obs_output_begin_data_capture()` and its body
//! `obs_output_begin_data_capture_internal()`
//! (`libobs/obs-output-begin-data-capture.c.h`, #6261).
//!
//! Output plugins call it once connected. A NULL output stops at the
//! `obs_output_valid()` diagnostic. Otherwise:
//!
//! - An output with an active delay begins its delayed capture instead
//!   (`begin_delayed_capture()`), and its answer is returned.
//! - An active output is refused before anything is reset.
//! - Otherwise the frame count and the delivered-packet flag are cleared; a
//!   raw output ([`reset_raw`]) resets its raw audio state; the capture check
//!   (`can_begin_data_capture()`) may refuse it. Then the encoders are paired
//!   for a video and audio output ([`pair`]), `data_active` is set, the
//!   capture is hooked, the interleaver's batch size is calculated, a service
//!   output's service is activated ([`service`]), "activate" is sent and
//!   only then is `active` set. Last comes "reconnect_success" (with
//!   `reconnecting` cleared after it), "starting" for a delay that became
//!   active meanwhile, or "start".
//!
//! The public wrapper clears `starting` after every call on a live output,
//! refused ones included, so that another output always sees this one as
//! starting or active while it needs its encoders.
//!
//! Every read and write of the output goes through [`Output`], in the
//! original's order, so the private layout, the atomics, the delayed
//! capture, the raw reset, the capture check, the pairing, the hook, the
//! batch size, the service and the signals stay in C.
use crate::output_start::{pair, reset_raw, service};
use core::ffi::CStr;

/// `obs_output_begin_data_capture`: the name its NULL check logs.
pub const BEGIN_DATA_CAPTURE: &CStr = c"obs_output_begin_data_capture";

/// One output, as `obs_output_begin_data_capture()` sees it.
pub trait Output {
    /// `obs_output_valid(output, func)`: false, after its debug log, for a
    /// NULL output.
    fn valid(&mut self, func: &'static CStr) -> bool;
    /// `delay_active(output)`: the loaded `delay_active` atomic.
    fn delay_active(&mut self) -> bool;
    /// `begin_delayed_capture(output)`.
    fn begin_delayed_capture(&mut self) -> bool;
    /// `active(output)`: the loaded `active` atomic.
    fn active(&mut self) -> bool;
    /// `os_atomic_set_long(&output->total_frames, 0)`.
    fn clear_total_frames(&mut self);
    /// `os_atomic_set_bool(&output->delivered_packet, false)`.
    fn clear_delivered_packet(&mut self);
    /// `output->info.flags`.
    fn flags(&mut self) -> u32;
    /// `reset_raw_output(output)`.
    fn reset_raw_output(&mut self);
    /// `can_begin_data_capture(output)`.
    fn can_begin_data_capture(&mut self) -> bool;
    /// `pair_encoders(output)`.
    fn pair_encoders(&mut self);
    /// `os_atomic_set_bool(&output->data_active, true)`.
    fn set_data_active(&mut self);
    /// `hook_data_capture(output)`.
    fn hook_data_capture(&mut self);
    /// `calculate_batch_size(output)`.
    fn calculate_batch_size(&mut self);
    /// `obs_service_activate(output->service)`.
    fn activate_service(&mut self);
    /// `do_output_signal(output, "activate")`.
    fn signal_activate(&mut self);
    /// `os_atomic_set_bool(&output->active, true)`.
    fn set_active(&mut self);
    /// `reconnecting(output)`: the loaded `reconnecting` atomic.
    fn reconnecting(&mut self) -> bool;
    /// `signal_reconnect_success(output)`.
    fn signal_reconnect_success(&mut self);
    /// `os_atomic_set_bool(&output->reconnecting, false)`.
    fn clear_reconnecting(&mut self);
    /// `do_output_signal(output, "starting")`.
    fn signal_starting(&mut self);
    /// `signal_start(output)`.
    fn signal_start(&mut self);
    /// `os_atomic_set_bool(&output->starting, false)`.
    fn clear_starting(&mut self);
}

/// `obs_output_begin_data_capture_internal(output)`.
fn begin_internal<O: Output>(output: &mut O) -> bool {
    if output.delay_active() {
        return output.begin_delayed_capture();
    }
    if output.active() {
        return false;
    }

    output.clear_total_frames();
    output.clear_delivered_packet();

    if reset_raw(output.flags()) {
        output.reset_raw_output();
    }

    if !output.can_begin_data_capture() {
        return false;
    }

    if pair(output.flags()) {
        output.pair_encoders();
    }

    output.set_data_active();
    output.hook_data_capture();

    output.calculate_batch_size();

    if service(output.flags()) {
        output.activate_service();
    }

    output.signal_activate();
    output.set_active();

    if output.reconnecting() {
        output.signal_reconnect_success();
        output.clear_reconnecting();
    } else if output.delay_active() {
        output.signal_starting();
    } else {
        output.signal_start();
    }

    true
}

/// `obs_output_begin_data_capture(output, flags)`; the flags are unused.
pub fn begin_data_capture<O: Output>(output: &mut O) -> bool {
    if !output.valid(BEGIN_DATA_CAPTURE) {
        return false;
    }

    let success = begin_internal(output);

    // Cleared only after `active` is set, so that another output always
    // sees this one as starting or active while it needs its encoders; also
    // cleared on failure, so that the flag cannot stay set.
    output.clear_starting();
    success
}
