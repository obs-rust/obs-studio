//! The staticlib the `obs-ffmpeg-mux` helper process links in the hybrid
//! backend: `ffmpeg_mux_main()`, and nothing else.
//!
//! Build it with the `release-unwind` profile. The helper completes the
//! recording after a panic, and with `panic = "abort"`, as `release` has for
//! the code inside OBS, it could not.

#![forbid(unsafe_code)]

#[cfg(not(panic = "unwind"))]
compile_error!("build obs-mux-helper-plugin with --profile release-unwind");

pub use obs_mux_helper::ffi;
