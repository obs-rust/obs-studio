#![deny(unsafe_code)]

pub mod bus;
#[allow(unsafe_code)]
mod ffi;
pub mod parameters;
mod platform;
pub mod state;

pub use ffi::{Engine, NativeClass, enumerate};

#[derive(Debug, PartialEq, Eq)]
pub struct Error(pub(crate) &'static str);

pub mod filter;

/// The VST3 installation folders of this host: the scanner searches them,
/// and a filter loads a module from a scene collection only inside them.
pub fn search_roots() -> Vec<std::path::PathBuf> {
    platform::search_roots()
}
