//! The `obs-ffmpeg-mux` helper process (#7693, step 2): the port of
//! `plugins/obs-ffmpeg/ffmpeg-mux/ffmpeg-mux.c.h`.
//!
//! OBS starts the helper for each recording and sends the encoded packets
//! through its stdin (`obs-mux-protocol`). The helper writes the file, so a
//! crash here ends the recording and nothing else.
//!
//! - [`args`] reads the command line,
//! - [`queue`] and [`writer`] are the file writer: FFmpeg's writes go to a
//!   queue, and a thread writes them to the file in large pieces,
//! - [`recording`] opens the output and writes packets,
//! - [`run`] is the main loop,
//! - [`host`] is what it needs from FFmpeg and the C library, and [`ffi`]
//!   provides that through a private C adapter (`mux-ffmpeg.h`).
//!
//! A panic must not lose the recording: [`run::run`] catches it, writes the
//! trailer, closes the file and returns the error exit code. The staticlib is
//! therefore built with the `release-unwind` profile.

#![deny(unsafe_code)]
#![allow(dead_code, unused_imports, clippy::all)] // RED: stubs

pub mod args;
pub mod host;
pub mod queue;
pub mod recording;
pub mod run;
pub mod writer;
