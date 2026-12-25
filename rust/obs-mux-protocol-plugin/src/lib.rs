//! The staticlib the `obs-ffmpeg-mux` helper links in the hybrid backend:
//! obs-mux-protocol's C ABI shim, and nothing else.
//!
//! Kept separate so `obs-mux-protocol` stays a plain rlib, as
//! `obs-filters-plugin` does (#7368).

#![forbid(unsafe_code)]

pub use obs_mux_protocol::ffi;
