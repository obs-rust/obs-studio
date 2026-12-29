//! Rust port of the game capture helpers of #7695: the named-pipe server of
//! `shared/ipc-util`, the end game capture listens on for the graphics
//! hook's log messages, and the start of the inject helper process
//! (`plugins/win-capture/inject-helper-start.h`).
//!
//! [`inject`] builds the helper's command line; [`ffi`] exports
//! `obs_gc_start_inject_helper()`, which makes both paths absolute through
//! libobs (`os_get_abs_path_ptr()`, as the C) and starts the helper. The
//! caller in `game-capture.c.h` logs the failures it reports.
//!
//! [`message`] puts one pipe message back together from the reads it took
//! and bounds it; it has no host code. The Windows server (an overlapped
//! message-mode named pipe and its reader thread) lives behind [`platform`],
//! and [`ffi`] exports `ipc_pipe_server_start()` and
//! `ipc_pipe_server_free()`, which the hybrid `plugins/win-capture` links in
//! place of the original C. The pipe client stays C: the graphics hook runs
//! inside games and links no Rust. The byte format on the pipe is unchanged.
//!
//! Intentional differences from the C, also in `rust/README.md`:
//! - A message longer than one 1024-byte read reaches the callback whole.
//!   The C server stopped reading for good at the first such message (its
//!   read reported `ERROR_MORE_DATA` and the loop ended), so every later
//!   hook log line was lost. A message over [`MAX_MESSAGE_SIZE`] is dropped
//!   and the server keeps reading.
//! - The bytes passed to the callback are always followed by a NUL that the
//!   size does not count, so `pipe_log()`'s `"%s"` stops inside the buffer
//!   even when the client sent a message without its terminator.
//! - A pipe name too long for the 512-byte `\\.\pipe\` path fails the start
//!   instead of hitting `strcat_s()`'s invalid-parameter handler.

#![deny(unsafe_code)]

#[allow(unsafe_code)] // the C ABI shim
pub mod ffi;
pub mod inject;
pub mod message;
mod platform;

pub use message::{MAX_MESSAGE_SIZE, MessageAssembler, READ_SIZE, Step};
