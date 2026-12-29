//! Rust port of `shared/media-playback/`, which plays every media source and
//! stinger (Phase 11 of the testing policy, #7691).
//!
//! Ported so far: [`decode`], the decoder and packet queue of one stream
//! (`decode.c.h`), and [`clock`], the playback clock of the media thread
//! and the preload cache (`clock.c.h`). The media thread and the preload cache
//! are still C and use the decoder through the unchanged `decode.h` and the
//! clock through `clock.h`.
//!
//! No crate links FFmpeg. As in the media-remux port, its calls and struct
//! layouts stay in a private C file (`decode-ffmpeg.c.h`), which [`ffi`] puts
//! behind owned Rust types.

#![deny(unsafe_code)]

pub mod clock;
pub mod decode;
#[allow(unsafe_code)] // the C ABI shim
pub mod ffi;
pub mod queue;
