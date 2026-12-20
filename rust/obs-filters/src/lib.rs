//! Rust port of the device-independent DSP in `plugins/obs-filters/`
//! (Phase 7 of the testing policy, the pilot decided on #444).
//!
//! [`gain`] is the sample loop of the gain filter's `filter_audio`
//! callback. Every `obs_source_info` callback stays C: the plugin's entry
//! points are unchanged, and `gain_filter_audio` calls [`ffi`] for the loop.

#![deny(unsafe_code)]

#[allow(unsafe_code)] // the C ABI shim
pub mod ffi;
pub mod gain;

/// `MAX_AV_PLANES` in `libobs/media-io/media-io-defs.h`: the length of
/// `struct obs_audio_data::data`.
pub const MAX_AV_PLANES: usize = 8;
