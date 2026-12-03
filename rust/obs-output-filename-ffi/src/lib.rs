//! The C ABI of `rust/obs-output-filename` (obs-rust/obs-studio#6114).
//!
//! The shims live with the safe core at `obs-output-filename/src/ffi/` and
//! are compiled here (as `rust/obs-preflight-ffi` compiles the preflight
//! ABI): they return memory the C frees with `free()`/`bfree()`, so their
//! object code references libobs, and the safe core's Rust test binary must
//! not have to resolve that. `rust/obs-frontend` and `rust/libobs-rust`
//! re-export this module, which is what links the shims.
//!
//! The same source is the one implementation: the split is a crate type, not
//! a copy.

#![deny(unsafe_code)]

pub use obs_output_filename::{Reservation, format_filename, platform, release, reserve};

// SAFETY: the C ABI boundary; every shim says why its arguments must be
// valid and converts them to the safe core.
#[allow(unsafe_code)]
#[path = "../../obs-output-filename/src/ffi/mod.rs"]
pub mod ffi;

pub use ffi::*;
