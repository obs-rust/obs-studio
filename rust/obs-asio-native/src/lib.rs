//! Native staticlib entrypoint exporting `obs-asio` C ABI symbols to `plugins/win-asio`.

#![forbid(unsafe_code)]

pub use obs_asio_core::ffi;
