//! Loadable OBS frontend control module. It never starts or shuts down libobs.
#![deny(unsafe_code)]
#[allow(unsafe_code, reason = "OBS module C ABI exports")]
mod ffi;
#[allow(unsafe_code, reason = "invoke resolved OBS host ABI callbacks")]
mod host;
mod platform;
