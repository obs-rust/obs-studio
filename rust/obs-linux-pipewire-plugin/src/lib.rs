//! The staticlib `plugins/linux-pipewire` links in the hybrid backend: the C
//! ABI shims of `obs-linux-pipewire` and nothing else.
//!
//! The next port in that plugin goes here too: two Rust staticlibs cannot share
//! a link, because each brings its own copy of std.

#![forbid(unsafe_code)]

pub use obs_linux_pipewire::ffi;
