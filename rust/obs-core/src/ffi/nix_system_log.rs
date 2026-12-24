//! C ABI for `libobs/obs-nix-system-log.c.h`: `log_system_info()`, which
//! `obs_startup()` calls (`obs.c.h` declares it without `EXPORT`, so it stays
//! hidden, `rust-hidden.d`). Each host has its own: this one is Linux's and
//! the BSDs', and the file has no code elsewhere.
//!
//! The safe core in [`crate::nix_system_log`] decides the lines, and
//! `platform::nix_system_log` reads the system. This file finds the processor
//! counts and the platform, calls the C's `obs_nix_x11_log_info()` for the X11
//! server line, and writes each line through `blog()`.
//!
//! Every line keeps its own format string and arguments, as in the C: a log
//! handler gets both, and the frontend's finds repeated lines by the format's
//! address.
//!
//! Intentional differences from C: a `NULL` text is written as `(null)` here,
//! which is what glibc prints for it and C leaves undefined; and a Flatpak
//! extension without a name logs no line (#3473).
#![cfg(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd"))]

use core::ffi::{c_char, c_int, c_longlong, c_ulonglong};
use std::ffi::CString;

use obs_util::config_file::{Config, OpenType};

use crate::ffi::nix_platform::obs_get_nix_platform;
use crate::nix_system_log::{
    self as core_log, FlatpakField, Host, Kernel, Line, Memory, Processor,
};
use crate::platform::nix_system_log as os;

const LOG_ERROR: c_int = 100;
const LOG_INFO: c_int = 300;

/// `OBS_NIX_PLATFORM_X11_EGL`.
const X11_EGL: core::ffi::c_uint = 1;

const FLATPAK_INFO: &str = "/.flatpak-info";

/// `blog()`'s type.
pub type Blog = unsafe extern "C" fn(level: c_int, format: *const c_char, ...);

unsafe extern "C" {
    fn blog(level: c_int, format: *const c_char, ...);
    fn os_get_physical_cores() -> c_int;
    fn os_get_logical_cores() -> c_int;
    fn obs_nix_x11_log_info();
}

/// `text` as a C string, up to its first NUL.
fn c_string(text: &[u8]) -> CString {
    CString::new(obs_util::dstr::cstr(text)).unwrap_or_default()
}

/// `text` as a C string, or `(null)` where the C passes `NULL`.
fn c_string_or_null(text: Option<&[u8]>) -> CString {
    c_string(text.unwrap_or(b"(null)"))
}

/// Writes `line` with the C's level, format and arguments.
///
/// # Safety
///
/// `blog` is libobs's `blog()` or a recorder that reads its arguments as the
/// format names them.
pub unsafe fn write_line(blog: Blog, line: &Line) {
    let text = |format: &core::ffi::CStr, text: &CString| {
        // SAFETY: a static format with one `%s`, and a live C string.
        unsafe { blog(LOG_INFO, format.as_ptr(), text.as_ptr()) }
    };
    let pair = |format: &core::ffi::CStr, first: &[u8], second: &[u8]| {
        let (first, second) = (c_string(first), c_string(second));
        // SAFETY: a static format with two `%s`, and two live C strings.
        unsafe { blog(LOG_INFO, format.as_ptr(), first.as_ptr(), second.as_ptr()) }
    };
    let plain = |level: c_int, format: &core::ffi::CStr| {
        // SAFETY: a static format without conversions.
        unsafe { blog(level, format.as_ptr()) }
    };
    match line {
        Line::CpuName(name) => text(c"CPU Name: %s", &c_string_or_null(name.as_deref())),
        Line::CpuSpeed(speed) => text(c"CPU Speed: %sMHz", &c_string_or_null(speed.as_deref())),
        Line::MissingDmesg => plain(LOG_INFO, c"CPU: Missing /var/run/dmesg.boot !"),
        Line::Cores { physical, logical } => {
            let format = c"Physical Cores: %d, Logical Cores: %d";
            // SAFETY: two ints for two `%d`.
            unsafe { blog(LOG_INFO, format.as_ptr(), *physical, *logical) }
        }
        Line::Memory { total_mb, free_mb } => {
            let format = c"Physical Memory: %lluMB Total, %lluMB Free";
            // SAFETY: two unsigned long longs for two `%llu`.
            unsafe {
                blog(
                    LOG_INFO,
                    format.as_ptr(),
                    c_ulonglong::from(*total_mb),
                    c_ulonglong::from(*free_mb),
                )
            }
        }
        Line::PhysicalMemory { total_mb } => {
            let format = c"Physical Memory: %lliMB Total";
            // SAFETY: a long long for `%lli`.
            unsafe { blog(LOG_INFO, format.as_ptr(), c_longlong::from(*total_mb)) }
        }
        Line::Kernel(Kernel { sysname, release }) => {
            pair(c"Kernel Version: %s %s", sysname, release)
        }
        Line::MissingOsRelease => plain(LOG_INFO, c"Distribution: Missing /etc/os-release !"),
        Line::Distribution { name, version } => pair(c"Distribution: %s %s", name, version),
        Line::UnreadableFlatpakInfo => plain(LOG_ERROR, c"Unable to open .flatpak-info file"),
        Line::Flatpak(field, value) => {
            let format = match field {
                FlatpakField::Branch => c"Flatpak Branch: %s",
                FlatpakField::Arch => c"Flatpak Arch: %s",
                FlatpakField::Commit => c"Flatpak Commit: %s",
                FlatpakField::Runtime => c"Flatpak Runtime: %s",
                FlatpakField::FrameworkVersion => c"Flatpak Framework Version: %s",
            };
            text(format, &c_string(value));
        }
        Line::AppExtensions => plain(LOG_INFO, c"App Extensions:"),
        Line::RuntimeExtensions => plain(LOG_INFO, c"Runtime Extensions:"),
        Line::Extension(name) => text(c" - %s", &c_string(name)),
        Line::Desktop {
            name,
            session: Some(session),
        } => pair(c"Desktop Environment: %s (%s)", name, session),
        Line::Desktop {
            name,
            session: None,
        } => text(c"Desktop Environment: %s", &c_string(name)),
        Line::SessionType(session) => text(c"Session Type: %s", &c_string(session)),
    }
}

/// This machine and libobs's own log.
struct Libobs;

impl Host for Libobs {
    const LOGS_SESSION: bool = os::LOGS_SESSION;

    fn processor(&mut self) -> Option<Processor> {
        os::processor()
    }
    fn cores(&mut self) -> (i32, i32) {
        // SAFETY: neither takes an argument; both only read cached counts.
        unsafe { (os_get_physical_cores(), os_get_logical_cores()) }
    }
    fn memory(&mut self) -> Option<Memory> {
        os::memory()
    }
    fn kernel(&mut self) -> Option<Kernel> {
        os::kernel()
    }
    fn in_flatpak(&mut self) -> bool {
        os::exists(FLATPAK_INFO)
    }
    fn flatpak_info(&mut self) -> Option<Config> {
        Config::open(FLATPAK_INFO.as_bytes(), OpenType::Existing).ok()
    }
    fn os_release(&mut self) -> Option<Vec<u8>> {
        os::read_file("/etc/os-release")
    }
    fn env(&mut self, name: &str) -> Option<Vec<u8>> {
        os::env(name)
    }
    fn on_x11(&mut self) -> bool {
        // SAFETY: obs_startup() runs on the thread that selects the platform.
        unsafe { obs_get_nix_platform() == X11_EGL }
    }
    fn log_x11_info(&mut self) {
        // SAFETY: the platform is X11, so its display is NULL (which the C
        // checks) or a live Display.
        unsafe { obs_nix_x11_log_info() }
    }
    fn log(&mut self, line: Line) {
        // SAFETY: libobs's own blog().
        unsafe { write_line(blog, &line) }
    }
}

/// `void log_system_info(void)`.
///
/// # Safety
///
/// Called by `obs_startup()`, with nothing changing the platform selection or
/// the environment meanwhile.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn log_system_info() {
    core_log::log_system_info(&mut Libobs);
}
