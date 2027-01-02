//! Rust port of the pure parts of `plugins/linux-pipewire/` (#7694).
//!
//! [`frame_layout`] finds the planes of a frame in the memory a PipeWire
//! server describes, [`frame_pacing`] chooses the captured frame each video
//! tick draws, and [`reconnect`] decides what a lost connection is and when to
//! try again. [`audio_layout`] finds the samples of an audio buffer for the
//! capture and the output, [`audio_clock`] times the chunks the capture
//! hands to libobs, and [`audio_settings`] lists the devices a user can pick
//! and clamps the settings. [`format_params`] chooses the formats a video
//! stream offers, [`video_view`] sizes, turns and flips a video stream as it
//! is drawn and reads the server version, and [`cursor`] reads the cursor a
//! server sends with a frame. None of them calls PipeWire. The C calls
//! [`ffi`].

#![deny(unsafe_code)]

pub mod audio_clock;
pub mod audio_format;
pub mod audio_layout;
pub mod audio_settings;
pub mod cursor;
#[allow(unsafe_code)] // the C ABI shim
pub mod ffi;
pub mod format_params;
pub mod frame_layout;
pub mod frame_pacing;
pub mod modifiers;
pub mod reconnect;
pub mod video_view;
