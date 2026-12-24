//! The staticlib `plugins/obs-outputs` links in the hybrid backend for its
//! packet writers: obs-outputs' C ABI shim, and nothing else.
//!
//! Kept separate so `obs-outputs` stays a plain rlib, as
//! `obs-filters-plugin` does (#7368).

#![forbid(unsafe_code)]

pub use obs_outputs::ffi;
