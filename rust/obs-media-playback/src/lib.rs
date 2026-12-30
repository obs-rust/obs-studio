//! Rust port of `shared/media-playback/`, which plays every media source and
//! stinger (Phase 11 of the testing policy, #7691).
//!
//! Ported so far: [`decode`], the decoder and packet queue of one stream
//! (`decode.c.h`); [`clock`], the playback clock of the media thread and the
//! preload cache (`clock.c.h`); [`frame_format`], what a decoded frame's
//! format and color values become in the frames the media thread sends
//! (`frame-format.c.h`); [`control`], the requests to the media thread and
//! what each of its turns takes from them (`control.c.h`); and
//! [`open_options`], what the media thread asks of FFmpeg when it opens and
//! seeks (`open-options.c.h`). The media thread and the preload cache are
//! still C and use them through the unchanged `decode.h`, `clock.h`,
//! `frame-format.h`, `control.h` and `open-options.h`.
//!
//! No crate links FFmpeg. As in the media-remux port, its calls and struct
//! layouts stay in a private C file (`decode-ffmpeg.c.h`), which [`ffi`] puts
//! behind owned Rust types.

#![deny(unsafe_code)]

pub mod clock;
pub mod control;
pub mod decode;
#[allow(unsafe_code)] // the C ABI shim
pub mod ffi;
pub mod frame_format;
pub mod open_options;
pub mod queue;
