//! The staticlib `shared/media-playback` links in the hybrid backend:
//! obs-media-playback's C ABI shim, and nothing else.
//!
//! Kept separate so `obs-media-playback` stays a plain rlib, as
//! `obs-happy-eyeballs-plugin` does (#592).

#![forbid(unsafe_code)]

pub use obs_media_playback::ffi;
