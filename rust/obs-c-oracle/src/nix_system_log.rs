//! `oracle_*` build of `libobs/obs-nix-system-log.c.h` over a fixture host
//! (oracle/nix_system_log_host.h). Linux only: its three functions are the
//! original as Linux, FreeBSD and OpenBSD compile it.

use core::ffi::{c_char, c_int, c_void};

/// `struct oracle_nsl_file`: `bytes` is NULL when it cannot be opened.
#[repr(C)]
pub struct OracleNslFile {
    pub bytes: *const c_char,
    pub size: usize,
}

/// `struct oracle_nsl_fixture`.
#[repr(C)]
pub struct OracleNslFixture {
    pub processor: OracleNslFile,
    pub os_release: OracleNslFile,
    pub flatpak: *const c_char,
    pub model: *const c_char,
    pub current_desktop: *const c_char,
    pub session_desktop: *const c_char,
    pub session_type: *const c_char,
    pub sysname: *const c_char,
    pub release: *const c_char,
    pub total: u64,
    pub available: u64,
    pub buffer: u64,
    pub physmem: i64,
    pub unit: u32,
    pub physical: c_int,
    pub logical: c_int,
    pub has_memory: bool,
    pub flatpak_exists: bool,
    pub x11: bool,
    pub line: unsafe extern "C" fn(
        param: *mut c_void,
        level: c_int,
        format: *const c_char,
        text: *const c_char,
    ),
    pub param: *mut c_void,
}

unsafe extern "C" {
    /// Sets this thread's fixture; it must outlive every call that logs.
    pub fn oracle_nsl_use(fixture: *const OracleNslFixture);
    pub fn oracle_nsl_log_linux();
    pub fn oracle_nsl_log_freebsd();
    pub fn oracle_nsl_log_openbsd();
    /// The recording `blog()`: formats the line and gives it to the fixture.
    pub fn oracle_nsl_blog(level: c_int, format: *const c_char, ...);
}
