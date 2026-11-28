//! Safe core of `libobs/obs-source-push-to-enable-signal.c.h`:
//! `obs_source_push_to_enable_signal_changed()` and the
//! `source_signal_push_to_changed()` builder it wraps, the signal step of the
//! push-to-mute and push-to-talk enable setters ([`crate::push_to_enable`]).
//!
//! A fixed calldata (the C's 128-byte stack buffer) gets `source`, the
//! source pointer, then `enabled`, the new value, and the caller's signal
//! (`push_to_mute_changed` or `push_to_talk_changed`) is emitted on the
//! source's own signal handler, synchronously, on the caller's thread (the
//! setters hold `audio_mutex` while it runs). Nothing is checked first: the
//! only callers already checked the source.
//!
//! No intentional differences from C.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::unreachable
)]

use core::ffi::CStr;

/// One push-to signal being built: a fixed calldata for one live source,
/// and the signal the caller names.
pub trait Calldata {
    /// `calldata_set_ptr(&data, name, source)`.
    fn set_source(&mut self, name: &'static CStr);
    /// `calldata_set_bool(&data, name, value)`.
    fn set_bool(&mut self, name: &'static CStr, value: bool);
    /// `signal_handler_signal(source->context.signals, signal, &data)`.
    fn emit(&mut self);
}

/// `obs_source_push_to_enable_signal_changed(source, signal, enabled)`.
pub fn signal_changed<C: Calldata>(data: &mut C, enabled: bool) {
    data.set_source(c"source");
    data.set_bool(c"enabled", enabled);
    data.emit();
}
