//! Safe core of the PulseAudio audio monitor's device enumeration (#7058):
//! the sink list `obs_enum_audio_monitoring_devices()` hands the settings UI,
//! and the backend's constant availability answer.
//!
//! The C half is
//! `libobs/audio-monitoring/pulse/pulseaudio-enum-devices.c.h`. It keeps the
//! callback state (`struct enum_cb`) and the control flow; the
//! `pa_sink_info_cb_t` libpulse calls, the read of the sink's two strings and
//! the call to the caller's callback are steps of
//! `pulseaudio-enum-devices-adapter.c.h`. This module makes the decisions:
//! which step runs, in what order, and what the callback's answer means.
//!
//! The order is the C's:
//!
//! - [`enumerate_devices()`] initializes the wrapper's shared context, asks
//!   for the sink list and unrefs the wrapper. Both return values are
//!   ignored, as the C ignores them: a failed init leaves the request to
//!   answer -1 without a libpulse call, and the unref runs either way.
//! - [`output_info()`] is one event of that list. At the end of the list
//!   (`eol`) it only signals; for a sink it calls the caller's callback when
//!   the previous answer asked to continue, stores the new answer, and
//!   signals whether or not the callback ran.
//! - [`available()`] is the backend's constant `true`, the answer
//!   `pulseaudio-monitoring-available.c.h` gives.
//!
//! What the core does not own is the wrapper's handles and the sink's
//! strings: they stay behind [`Host`], whose shipped implementation
//! (`ffi/pulse_enum_devices.rs` over
//! `pulseaudio-enum-devices-adapter.c.h`) keeps every pointer on its side of
//! the ABI.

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

use core::ffi::CStr;

/// The C state the enumeration's rules run on. Each method is one call of
/// `pulseaudio-enum-devices.c.h` or of the adapter it includes, and the ones
/// that touch libpulse name that call.
pub trait Host {
    /// `pulseaudio_init()`: the wrapper's shared mainloop and context, or
    /// nothing when the init failed (the sink list request then returns -1
    /// without a libpulse call).
    fn init(&mut self);
    /// `pulse_enum_get_sink_info_list(pulseaudio_output_info, ecb)`: asks for
    /// the sink list; every sink, then the end of the list, reaches
    /// [`output_info()`] before this returns.
    fn get_sink_info_list(&mut self);
    /// `pulseaudio_unref()`.
    fn unref(&mut self);
    /// `pulseaudio_signal(0)`: wakes the wrapper's mainloop without waiting
    /// for it to accept.
    fn signal(&mut self);
    /// `ecb->cont`: whether the callback may run for the next event.
    fn cont(&self) -> bool;
    /// `ecb->cont = ...`: the callback's answer.
    fn set_cont(&mut self, cont: bool);
    /// `pulse_enum_call_callback(ecb->cb, ecb->data, description, name)`:
    /// `true` keeps walking. `None` is the C's NULL string.
    fn call_callback(&mut self, description: Option<&CStr>, name: Option<&CStr>) -> bool;
}

/// `pulseaudio_output_info()`: one event of the sink list. The end of the
/// list signals and returns; a sink calls the caller's callback when the
/// previous answer said to continue, stores the new answer, and signals.
pub fn output_info<H: Host>(
    host: &mut H,
    eol: bool,
    description: Option<&CStr>,
    name: Option<&CStr>,
) {
    if eol {
        host.signal();
        return;
    }
    if host.cont() {
        let cont = host.call_callback(description, name);
        host.set_cont(cont);
    }
    host.signal();
}

/// `obs_enum_audio_monitoring_devices()`: initialize the wrapper, walk the
/// sink list and unref, ignoring both return values as the C does.
pub fn enumerate_devices<H: Host>(host: &mut H) {
    host.init();
    host.get_sink_info_list();
    host.unref();
}

/// `obs_audio_monitoring_available()`: the PulseAudio backend always has a
/// monitoring device to offer.
pub fn available() -> bool {
    true
}
