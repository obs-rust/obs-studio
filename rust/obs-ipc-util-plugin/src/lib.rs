//! The staticlib `plugins/win-capture` links in the hybrid backend, through
//! `OBS::ipc-util`: obs-ipc-util's C ABI shim (the pipe server and the
//! inject helper's start), and nothing else.
//!
//! Kept separate so `obs-ipc-util` stays a plain rlib: an rlib + staticlib
//! crate broke obs-nvenc's own test build on windows-msvc (#592).

#![forbid(unsafe_code)]

pub use obs_ipc_util::ffi;
