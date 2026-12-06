//! `obs_output_can_begin_data_capture()`
//! (`libobs/obs-output-can-begin-data-capture.c.h`, #6231).
//!
//! The caller's flags are ignored. A NULL output stops at the
//! `obs_output_valid()` diagnostic and answers false. Otherwise the loaded
//! `delay_active` and `active` atomics go through
//! [`begin_gate`](crate::video_checks::begin_gate): an active delay answers
//! true and an active output false, both without joining; else the last
//! end-capture thread, running or finished, is joined, and the answer is
//! `can_begin_data_capture()`: whether the output has the video, audio,
//! encoders and service its own flags ask for.
//!
//! Every read and write of the output goes through [`Output`], in the
//! original's order, so the private layout, the join and the presence check
//! stay in C.
use crate::video_checks::{BeginGate, begin_gate};
use core::ffi::CStr;

/// `obs_output_can_begin_data_capture`: the name its NULL check logs.
pub const CAN_BEGIN_DATA_CAPTURE: &CStr = c"obs_output_can_begin_data_capture";

/// One output, as `obs_output_can_begin_data_capture()` sees it.
pub trait Output {
    /// `obs_output_valid(output, func)`: false, after its debug log, for a
    /// NULL output.
    fn valid(&mut self, func: &'static CStr) -> bool;
    /// `delay_active(output)`: the loaded `delay_active` atomic.
    fn delay_active(&mut self) -> bool;
    /// `active(output)`: the loaded `active` atomic.
    fn active(&mut self) -> bool;
    /// `join_end_data_capture_thread(output)`: joins the last end-capture
    /// thread when it is joinable.
    fn join_end_data_capture_thread(&mut self);
    /// `can_begin_data_capture(output)`: the output has what its flags ask
    /// for.
    fn ready(&mut self) -> bool;
}

/// `obs_output_can_begin_data_capture(output, flags)`; `flags` is ignored,
/// as in C.
pub fn can_begin_data_capture<O: Output>(output: &mut O, flags: u32) -> bool {
    let _ = flags;
    if !output.valid(CAN_BEGIN_DATA_CAPTURE) {
        return false;
    }
    // The C passes both loads as arguments, in an unspecified order; both
    // are plain atomic loads, read here delay first.
    let delay_active = output.delay_active();
    let active = output.active();
    match begin_gate(delay_active, active) {
        BeginGate::Ready => true,
        BeginGate::Refuse => false,
        BeginGate::Check => {
            output.join_end_data_capture_thread();
            output.ready()
        }
    }
}
