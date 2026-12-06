//! The original `shared/happy-eyeballs` C, compiled under `oracle_` names by
//! `oracle/happy_eyeballs.c`, for Tier 3 loopback differential tests.

use core::ffi::{c_char, c_int, c_ulong, c_void};

/// `SOCKET`: `int` on POSIX, `UINT_PTR` on Winsock.
#[cfg(unix)]
pub type CSocket = c_int;
/// `SOCKET`: `UINT_PTR` on Winsock.
#[cfg(windows)]
pub type CSocket = usize;

/// `socklen_t`: `u32` on POSIX, `int` on Winsock.
#[cfg(unix)]
pub type CSockLen = u32;
/// `socklen_t`: `int` on Winsock.
#[cfg(windows)]
pub type CSockLen = c_int;

unsafe extern "C" {
    pub fn oracle_happy_eyeballs_create(context: *mut *mut c_void) -> c_int;
    pub fn oracle_happy_eyeballs_connect(
        context: *mut c_void,
        hostname: *const c_char,
        port: c_int,
    ) -> c_int;
    pub fn oracle_happy_eyeballs_set_bind_addr(
        context: *mut c_void,
        addr_len: CSockLen,
        addr: *mut c_void,
    ) -> c_int;
    pub fn oracle_happy_eyeballs_get_socket_fd(context: *const c_void) -> CSocket;
    pub fn oracle_happy_eyeballs_get_remote_addr(
        context: *const c_void,
        addr: *mut c_void,
    ) -> c_int;
    pub fn oracle_happy_eyeballs_get_error_code(context: *const c_void) -> c_int;
    pub fn oracle_happy_eyeballs_get_error_message(context: *const c_void) -> *const c_char;
    pub fn oracle_happy_eyeballs_get_name_resolution_time_ns(context: *const c_void) -> u64;
    pub fn oracle_happy_eyeballs_get_connection_time_ns(context: *const c_void) -> u64;
    pub fn oracle_happy_eyeballs_try(context: *mut c_void) -> c_int;
    pub fn oracle_happy_eyeballs_timedwait(context: *mut c_void, millis: c_ulong) -> c_int;
    pub fn oracle_happy_eyeballs_timedwait_default(context: *mut c_void) -> c_int;
    pub fn oracle_happy_eyeballs_destroy(context: *mut c_void) -> c_int;
}
