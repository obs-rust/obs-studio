//! The staticlib `plugins/obs-outputs` links in the hybrid backend: the C ABI
//! shims of its packet writers (#7692) and of happy-eyeballs, and nothing else.
//!
//! One archive holds both because two Rust staticlibs cannot share a link:
//! each brings its own copy of std, and their symbols clash. The next port in
//! `plugins/obs-outputs` goes here too. `obs-happy-eyeballs-plugin` stays for
//! the targets that need only happy-eyeballs.

#![forbid(unsafe_code)]

pub use obs_happy_eyeballs::ffi as happy_eyeballs;
pub use obs_outputs::ffi as outputs;
