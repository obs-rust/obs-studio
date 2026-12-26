//! The staticlib `plugins/obs-ffmpeg` links in the hybrid backend: the C ABI
//! shims of the media decoder (#7691) and of the ffmpeg-mux outputs' packet
//! handling (#7693), and nothing else.
//!
//! One archive holds both because two Rust staticlibs cannot share a link:
//! each brings its own copy of std, and their symbols clash. The next port in
//! `plugins/obs-ffmpeg` goes here too. `obs-media-playback-plugin` stays for
//! the targets that need only the decoder.

#![forbid(unsafe_code)]

pub use obs_media_playback::ffi as media_playback;
pub use obs_mux_writer::ffi as mux_writer;
