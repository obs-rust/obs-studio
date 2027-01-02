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
//! - [`uploads`] sends the files of an HLS stream,
//! - [`run`] is the main loop,
//! - [`host`] is what it needs from FFmpeg and the C library.
//!
//! `obs-mux-helper-plugin` provides that through a private C adapter
//! (`mux-ffmpeg.h`). The calls are not in this crate: on Windows a test binary
//! that links it would need the adapter and FFmpeg.
//!
//! A panic must not lose the recording: [`run::run`] catches it, writes the
//! trailer, closes the file and returns the error exit code. The staticlib is
//! therefore built with the `release-unwind` profile.

#![deny(unsafe_code)]

pub mod args;
pub mod host;
pub mod queue;
pub mod recording;
pub mod run;
#[allow(unsafe_code)] // libtsan
mod tsan;
pub mod uploads;
pub mod writer;
