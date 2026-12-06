//! `obs_output_pause()` (`libobs/obs-output-pause-entry.c.h`, #6236).
//!
//! A NULL output stops at the `obs_output_valid()` diagnostic and answers
//! false. An output whose flags lack `OBS_OUTPUT_CAN_PAUSE`
//! ([`allowed`](crate::output_pause::allowed)), then an inactive one, answers
//! false. An output already in the wanted state
//! ([`already`](crate::output_pause::already)) answers true at once, with no
//! signal and no log. Otherwise an encoded output pauses or unpauses its
//! encoders and a raw output its own pause record; on success the `paused`
//! atomic is stored, the `pause` or `unpause` signal sent and
//! `output <name> paused` or `unpaused` logged at `LOG_INFO`.
//!
//! Every read and write of the output goes through [`Output`], in the
//! original's order, so the private layout, the encoder and raw pause, the
//! signal and the log line stay in C.
use crate::output_pause::{allowed, already};
use core::ffi::CStr;

/// `obs_output_pause`: the name its NULL check logs.
pub const PAUSE: &CStr = c"obs_output_pause";
/// The signal of a pause.
pub const SIGNAL_PAUSE: &CStr = c"pause";
/// The signal of an unpause.
pub const SIGNAL_UNPAUSE: &CStr = c"unpause";

/// One output, as `obs_output_pause()` sees it.
pub trait Output {
    /// `obs_output_valid(output, func)`: false, after its debug log, for a
    /// NULL output.
    fn valid(&mut self, func: &'static CStr) -> bool;
    /// `output->info.flags`.
    fn flags(&mut self) -> u32;
    /// The loaded `active` atomic.
    fn active(&mut self) -> bool;
    /// The loaded `paused` atomic.
    fn paused(&mut self) -> bool;
    /// `flag_encoded(output)`.
    fn encoded(&mut self) -> bool;
    /// `obs_encoded_output_pause(output, pause)`.
    fn encoded_pause(&mut self, pause: bool) -> bool;
    /// `obs_raw_output_pause(output, pause)`.
    fn raw_pause(&mut self, pause: bool) -> bool;
    /// Stores the `paused` atomic.
    fn set_paused(&mut self, pause: bool);
    /// `do_output_signal(output, signal)`.
    fn signal(&mut self, signal: &'static CStr);
    /// `blog(LOG_INFO, "output %s %spaused", name, prefix)`.
    fn log_paused(&mut self, prefix: &'static CStr);
}

/// `obs_output_pause(output, pause)`.
pub fn pause<O: Output>(output: &mut O, pause: bool) -> bool {
    if !output.valid(PAUSE) {
        return false;
    }
    let flags = output.flags();
    if !allowed(flags) {
        return false;
    }
    if !output.active() {
        return false;
    }
    let paused = output.paused();
    if already(paused, pause) {
        return true;
    }

    let success = if output.encoded() {
        output.encoded_pause(pause)
    } else {
        output.raw_pause(pause)
    };
    if success {
        output.set_paused(pause);
        output.signal(if pause { SIGNAL_PAUSE } else { SIGNAL_UNPAUSE });
        output.log_paused(if pause { c"" } else { c"un" });
    }
    success
}
