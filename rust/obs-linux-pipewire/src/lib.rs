//! Rust port of the pure parts of `plugins/linux-pipewire/` (#7694).
//!
//! [`frame_layout`] finds the planes of a frame in the memory a PipeWire
//! server describes, [`frame_pacing`] chooses the captured frame each video
//! tick draws, and [`reconnect`] decides what a lost connection is and when to
//! try again. None of them calls PipeWire. The C calls [`ffi`].

#![deny(unsafe_code)]

#[allow(unsafe_code)] // the C ABI shim
pub mod ffi;
pub mod frame_layout;
pub mod frame_pacing;
pub mod reconnect;
