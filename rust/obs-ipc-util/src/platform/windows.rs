//! The Windows named-pipe server: one message-mode pipe instance, an
//! overlapped connect, and a reader thread that hands each message to the
//! callback. It works on the caller's `struct ipc_pipe_server`
//! (`shared/ipc-util/ipc-util/pipe-windows.h`), which game capture embeds in
//! its own state, so the field layout is the C one.

use std::ffi::{CStr, c_void};

type Handle = *mut c_void;


/// `OVERLAPPED`.
#[repr(C)]
pub struct Overlapped {
    internal: usize,
    internal_high: usize,
    offset: u32,
    offset_high: u32,
    event: Handle,
}

/// `ipc_pipe_read_t`: `(param, data, size)`; `(param, NULL, 0)` once the
/// connection ends.
pub type ReadCallback = unsafe extern "C" fn(param: *mut c_void, data: *mut u8, size: usize);

/// `struct ipc_pipe_server` from `pipe-windows.h`, field for field. The Rust
/// server leaves `read_data`, `size` and `capacity` zero: its reader thread
/// keeps the message it assembles.
#[repr(C)]
pub struct IpcPipeServer {
    pub overlap: Overlapped,
    pub handle: Handle,
    pub ready_event: Handle,
    pub stop_event: Handle,
    pub thread: Handle,
    pub read_data: *mut u8,
    pub size: usize,
    pub capacity: usize,
    pub read_callback: Option<ReadCallback>,
    pub param: *mut c_void,
}

/// RED stub: the server is not ported yet.
///
/// # Safety
/// `pipe` points to a writable `struct ipc_pipe_server`.
pub unsafe fn server_start(
    pipe: *mut IpcPipeServer,
    _name: &CStr,
    _read_callback: Option<ReadCallback>,
    _param: *mut c_void,
) -> bool {
    // SAFETY: the caller's struct.
    unsafe { server_free(pipe) };
    false
}

/// RED stub.
///
/// # Safety
/// `pipe` is NULL or points to a `struct ipc_pipe_server`.
pub unsafe fn server_free(pipe: *mut IpcPipeServer) {
    if !pipe.is_null() {
        // SAFETY: the caller's struct.
        unsafe { std::ptr::write_bytes(pipe, 0, 1) };
    }
}
