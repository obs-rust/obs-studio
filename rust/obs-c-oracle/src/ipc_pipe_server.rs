//! The original named-pipe server of `shared/ipc-util`, compiled under
//! `oracle_` names by `oracle/ipc_pipe_server_windows.c`, for the Tier 3
//! differential tests of `rust/obs-ipc-util` (#7695). Windows-only.

use core::ffi::{c_char, c_void};

/// `ipc_pipe_read_t`.
pub type ReadCallback = unsafe extern "C" fn(param: *mut c_void, data: *mut u8, size: usize);

unsafe extern "C" {
    /// The original `ipc_pipe_server_start()`; `pipe` is a zeroed
    /// `struct ipc_pipe_server`.
    pub fn oracle_ipc_pipe_server_start(
        pipe: *mut c_void,
        name: *const c_char,
        read_callback: ReadCallback,
        param: *mut c_void,
    ) -> bool;
    /// The original `ipc_pipe_server_free()`.
    pub fn oracle_ipc_pipe_server_free(pipe: *mut c_void);
    /// Writes up to `count` field offsets of `struct ipc_pipe_server`, in
    /// declaration order, and returns its size.
    pub fn oracle_ipc_pipe_server_layout(offsets: *mut usize, count: usize) -> usize;
}
