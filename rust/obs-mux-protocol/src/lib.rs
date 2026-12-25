//! The pipe protocol between `obs-ffmpeg` and its `obs-ffmpeg-mux` helper
//! (#7693, step 1): a stream of `struct ffm_packet_info` headers
//! (`plugins/obs-ffmpeg/ffmpeg-mux/ffmpeg-mux.h`), each followed by
//! `size` bytes of payload.
//!
//! [`message`] decodes and checks a header, [`reader`] reads messages through
//! a read callback. The helper keeps `stdin` and the FFmpeg calls in C and
//! reads through [`ffi`]. The wire format is the C struct's own bytes, so a
//! helper and a plugin from different releases still understand each other.

#![deny(unsafe_code)]

#[allow(unsafe_code)] // the C ABI shim
pub mod ffi;
pub mod message;
pub mod reader;
