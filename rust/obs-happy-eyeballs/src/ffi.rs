//! The C ABI of `shared/happy-eyeballs/happy-eyeballs.h`: the symbols
//! librtmp calls. The hybrid `plugins/obs-outputs` links this crate's
//! staticlib instead of the original object library; the C reference keeps
//! the original.

use crate::connector::{HappyEyeballs, SUCCESS};
use crate::platform::{self, EINVAL, RawSocket};
use core::ffi::{c_char, c_int, c_void};
use std::ffi::CStr;

/// `socklen_t` on the C side.
#[cfg(unix)]
pub type SockLen = u32;
/// `socklen_t` on the C side (Winsock's is `int`).
#[cfg(windows)]
pub type SockLen = c_int;

/// `struct happy_eyeballs_ctx` on the C side is this boxed connector.
pub type Context = HappyEyeballs;

/// `happy_eyeballs_create()`.
///
/// # Safety
/// `context` must be a writable pointer for one context pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn happy_eyeballs_create(context: *mut *mut Context) -> c_int {
    if context.is_null() {
        return -EINVAL;
    }
    // SAFETY: the caller supplied a writable out-pointer.
    unsafe {
        *context = std::ptr::null_mut();
    }
    let connector = Box::new(HappyEyeballs::new());
    // SAFETY: the caller supplied a writable out-pointer.
    unsafe {
        *context = Box::into_raw(connector);
    }
    SUCCESS
}

/// `happy_eyeballs_connect()`.
///
/// # Safety
/// `context` must be a live context from [`happy_eyeballs_create`], and
/// `hostname` a NUL-terminated string for the duration of the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn happy_eyeballs_connect(
    context: *mut Context,
    hostname: *const c_char,
    port: c_int,
) -> c_int {
    if context.is_null() || hostname.is_null() || port == 0 {
        return -EINVAL;
    }
    let Ok(port) = u16::try_from(port) else {
        return -EINVAL;
    };
    // SAFETY: the caller guarantees a live context and NUL-terminated host.
    let (context, hostname) = unsafe { (&mut *context, CStr::from_ptr(hostname)) };
    context.connect(&hostname.to_string_lossy(), port)
}

/// `happy_eyeballs_set_bind_addr()`.
///
/// # Safety
/// `context` must be a live context. When non-NULL, `addr` must point to
/// `addr_len` readable bytes of a `struct sockaddr_storage`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn happy_eyeballs_set_bind_addr(
    context: *mut Context,
    addr_len: SockLen,
    addr: *mut c_void,
) -> c_int {
    if context.is_null() {
        return -EINVAL;
    }
    // SAFETY: the caller guarantees a live context.
    let context = unsafe { &mut *context };
    let address = if !addr.is_null() && addr_len > 0 {
        // SAFETY: the caller promises `addr_len` readable bytes.
        unsafe { platform::addr_from_storage(addr.cast(), u32::try_from(addr_len).unwrap_or(0)) }
    } else {
        None
    };
    context.set_bind_addr(address);
    SUCCESS
}

/// `happy_eyeballs_get_socket_fd()`.
///
/// # Safety
/// `context` must be a live context or NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn happy_eyeballs_get_socket_fd(context: *const Context) -> RawSocket {
    if context.is_null() {
        return (-EINVAL) as RawSocket;
    }
    // SAFETY: the caller guarantees a live context.
    unsafe { &*context }.socket_fd()
}

/// `happy_eyeballs_get_remote_addr()`.
///
/// # Safety
/// `context` must be live or NULL; when non-NULL, `addr` must point to a
/// writable `struct sockaddr_storage`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn happy_eyeballs_get_remote_addr(
    context: *const Context,
    addr: *mut c_void,
) -> c_int {
    if context.is_null() || addr.is_null() {
        return -EINVAL;
    }
    // SAFETY: the caller guarantees a live context.
    let Some(address) = (unsafe { &*context }).remote_addr() else {
        return 0;
    };
    // SAFETY: `addr` points to a sockaddr_storage (128 bytes on every host).
    unsafe { platform::copy_addr(&address, addr.cast(), 128) as c_int }
}

/// `happy_eyeballs_get_error_code()`.
///
/// # Safety
/// `context` must be a live context or NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn happy_eyeballs_get_error_code(context: *const Context) -> c_int {
    if context.is_null() {
        return -EINVAL;
    }
    // SAFETY: the caller guarantees a live context.
    unsafe { &*context }.error_code()
}

/// `happy_eyeballs_get_error_message()`.
///
/// # Safety
/// `context` must be a live context or NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn happy_eyeballs_get_error_message(
    context: *const Context,
) -> *const c_char {
    if context.is_null() {
        return std::ptr::null();
    }
    // SAFETY: the caller guarantees a live context.
    unsafe { &*context }
        .error_message()
        .map_or(std::ptr::null(), |message| message.as_ptr())
}

/// `happy_eyeballs_get_name_resolution_time_ns()`.
///
/// # Safety
/// `context` must be a live context or NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn happy_eyeballs_get_name_resolution_time_ns(
    context: *const Context,
) -> u64 {
    if context.is_null() {
        return 0;
    }
    // SAFETY: the caller guarantees a live context.
    unsafe { &*context }.name_resolution_time_ns()
}

/// `happy_eyeballs_get_connection_time_ns()`.
///
/// # Safety
/// `context` must be a live context or NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn happy_eyeballs_get_connection_time_ns(context: *const Context) -> u64 {
    if context.is_null() {
        return 0;
    }
    // SAFETY: the caller guarantees a live context.
    unsafe { &*context }.connection_time_ns()
}

/// `happy_eyeballs_try()`.
///
/// # Safety
/// `context` must be a live context or NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn happy_eyeballs_try(context: *mut Context) -> c_int {
    if context.is_null() {
        return -EINVAL;
    }
    // SAFETY: the caller guarantees a live context.
    unsafe { &mut *context }.try_complete()
}

/// `happy_eyeballs_timedwait()`.
///
/// # Safety
/// `context` must be a live context or NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn happy_eyeballs_timedwait(
    context: *mut Context,
    time_in_millis: std::ffi::c_ulong,
) -> c_int {
    if context.is_null() {
        return -EINVAL;
    }
    // SAFETY: the caller guarantees a live context.
    unsafe { &mut *context }.timedwait(std::time::Duration::from_millis(u64::from(time_in_millis)))
}

/// `happy_eyeballs_timedwait_default()`.
///
/// # Safety
/// `context` must be a live context or NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn happy_eyeballs_timedwait_default(context: *mut Context) -> c_int {
    if context.is_null() {
        return -EINVAL;
    }
    // SAFETY: the caller guarantees a live context.
    unsafe { &mut *context }.timedwait_default()
}

/// `happy_eyeballs_destroy()`. The winning socket is deliberately left open.
///
/// # Safety
/// `context` must come from [`happy_eyeballs_create`] and not be used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn happy_eyeballs_destroy(context: *mut Context) -> c_int {
    if context.is_null() {
        return -EINVAL;
    }
    // SAFETY: the caller transfers the box back exactly once.
    drop(unsafe { Box::from_raw(context) });
    SUCCESS
}

/// Not part of the C API: the tests' socket close helper, which keeps the
/// same host-specific `SOCKET` type as the getter.
pub fn close_socket(socket: RawSocket) {
    platform::close_raw(socket);
}
