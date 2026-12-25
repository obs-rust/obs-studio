//! The graphics thread's priority request (#7802): a hidden entry inside
//! libobs, called by `obs_host_graphics_thread_begin()` in `obs-nix.c`
//! (Linux and the BSDs) as the first thing the thread does. The C reference
//! builds `obs-nix-graphics-thread-reference.c` instead, which leaves the
//! thread at default priority as the C did.

use core::ffi::{c_char, c_int};

const LOG_INFO: c_int = 300;

unsafe extern "C" {
    fn blog(level: c_int, format: *const c_char, ...);
}

/// Asks for high priority for the calling thread and logs what it got.
#[unsafe(no_mangle)]
pub extern "C" fn obs_nix_graphics_thread_raise_priority() {
    let Some(line) = crate::platform::raise_graphics_thread_priority() else {
        return;
    };
    let line = std::ffi::CString::new(line).unwrap_or_default();
    // SAFETY: one `%s` with one NUL-terminated string.
    unsafe { blog(LOG_INFO, c"%s".as_ptr(), line.as_ptr()) };
}
