//! The pipe protocol between `obs-ffmpeg` and its `obs-ffmpeg-mux` helper
//! (#7693, step 1): a stream of `struct ffm_packet_info` headers
//! (`plugins/obs-ffmpeg/ffmpeg-mux/ffmpeg-mux.h`), each followed by
//! `size` bytes of payload.
//!
//! [`message`] decodes and checks a header, [`reader`] reads messages through
//! a read callback. `obs-mux-helper` is the helper that uses them. The wire format is the C struct's own bytes, so a
//! helper and a plugin from different releases still understand each other.

#![forbid(unsafe_code)]

pub mod message;
pub mod reader;
