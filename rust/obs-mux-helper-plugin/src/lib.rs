//! The staticlib the `obs-ffmpeg-mux` helper process links in the hybrid
//! backend: `ffmpeg_mux_main()`, and the C adapter's functions behind
//! `obs_mux_helper::host`. No test binary links this crate.
//!
//! Build it with the `release-unwind` profile. The helper completes the
//! recording after a panic, and with `panic = "abort"`, as `release` has for
//! the code inside OBS, it could not.

#![deny(unsafe_code)]

#[cfg(not(panic = "unwind"))]
compile_error!("build obs-mux-helper-plugin with --profile release-unwind");

#[allow(unsafe_code)] // the C ABI shim
pub mod ffi;
