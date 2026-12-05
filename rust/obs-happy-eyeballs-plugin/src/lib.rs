//! The staticlib `plugins/obs-outputs` links in the hybrid backend:
//! obs-happy-eyeballs' C ABI shim, and nothing else.
//!
//! Kept separate so `obs-happy-eyeballs` stays a plain rlib: an rlib +
//! staticlib crate broke obs-nvenc's own test build on windows-msvc (#592).

#![forbid(unsafe_code)]

pub use obs_happy_eyeballs::ffi;
