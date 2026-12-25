//! Rust port of the packet writers in `plugins/obs-outputs/` (#7692).
//!
//! [`flv`] writes the FLV tags of `flv-mux.c.h`, and [`amf`] the AMF0 values
//! in them. Both are pure: packet in, bytes out. The libobs queries, the
//! allocation and the file I/O stay in the C shim, which calls [`ffi`].

#![deny(unsafe_code)]

pub mod amf;
#[allow(unsafe_code)] // the C ABI shim
pub mod ffi;
pub mod flv;
