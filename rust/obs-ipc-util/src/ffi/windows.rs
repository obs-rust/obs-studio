//! The two exported server functions, over [`crate::platform`].

pub use crate::platform::{IpcPipeServer, ReadCallback};
use crate::platform::{server_free, server_start};
use std::ffi::{CStr, c_char, c_void};

/// `ipc_pipe_server_start()`: create the pipe `\\.\pipe\<name>`, start the
/// overlapped connect and the reader thread. On failure the struct is freed
/// and cleared, as in the C.
///
/// # Safety
/// `pipe` is NULL or points to a writable, zeroed `struct ipc_pipe_server`
/// that stays in place until [`ipc_pipe_server_free`]; `name` is NULL or a
/// NUL-terminated string; `read_callback` and `param` stay valid until the
/// server is freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ipc_pipe_server_start(
    pipe: *mut IpcPipeServer,
    name: *const c_char,
    read_callback: Option<ReadCallback>,
    param: *mut c_void,
) -> bool {
    if pipe.is_null() {
        return false;
    }
    if name.is_null() {
        // SAFETY: the caller's zeroed struct.
        unsafe { server_free(pipe) };
        return false;
    }
    // SAFETY: a NUL-terminated name, per the contract.
    let name = unsafe { CStr::from_ptr(name) };
    // SAFETY: forwarded contract.
    unsafe { server_start(pipe, name, read_callback, param) }
}

/// `ipc_pipe_server_free()`.
///
/// # Safety
/// `pipe` is NULL or points to a `struct ipc_pipe_server` that is zeroed or
/// was set up by [`ipc_pipe_server_start`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ipc_pipe_server_free(pipe: *mut IpcPipeServer) {
    // SAFETY: forwarded contract.
    unsafe { server_free(pipe) };
}
