//! Rust port of the device-independent DSP in `plugins/obs-filters/`
//! (Phase 7 of the testing policy, the pilot decided on #444).
//!
//! [`gain`], [`polarity`], [`limiter`], [`noise_gate`], [`expander`]
//! and [`noise_suppress`] are the sample loops of these filters' `filter_audio` callbacks. Every `obs_source_info` callback stays
//! C: the plugin's entry points are unchanged, and the callbacks call [`ffi`]
//! for the loops.

#![deny(unsafe_code)]

pub mod expander;
#[allow(unsafe_code)] // the C ABI shim
pub mod ffi;
pub mod gain;
pub mod limiter;
mod math;
pub mod noise_gate;
pub mod noise_suppress;
pub mod polarity;

/// `MAX_AV_PLANES` in `libobs/media-io/media-io-defs.h`: the length of
/// `struct obs_audio_data::data`.
pub const MAX_AV_PLANES: usize = 8;
