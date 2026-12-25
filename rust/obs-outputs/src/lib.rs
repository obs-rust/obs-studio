//! Rust port of the packet writers in `plugins/obs-outputs/` (#7692).
//!
//! [`flv`] writes the FLV tags of `flv-mux.c.h`, and [`amf`] the AMF0 values
//! in them. [`hevc`] and [`av1`] write the codec headers of `rtmp-hevc.c.h`
//! and `rtmp-av1.c.h`, and [`mp4`] the boxes of `mp4-mux.c.h`. All are pure:
//! packets or a description of the movie in, bytes out. The libobs queries, the
//! allocation and the file I/O stay in the C shim, which calls [`ffi`].

#![deny(unsafe_code)]

pub mod amf;
pub mod av1;
#[allow(unsafe_code)] // the C ABI shim
pub mod ffi;
pub mod flv;
pub mod hevc;
pub mod mp4;
