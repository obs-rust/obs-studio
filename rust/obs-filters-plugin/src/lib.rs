//! The staticlib `plugins/obs-filters` links in the hybrid backend:
//! obs-filters' C ABI shim, and nothing else.
//!
//! Kept separate so `obs-filters` stays a plain rlib, as
//! `obs-happy-eyeballs-plugin` does (#592).

#![forbid(unsafe_code)]

pub use obs_filters::ffi;
