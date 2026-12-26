//! The graphics thread's priority request (#7802): hidden entries inside
//! libobs, called by `obs_host_graphics_thread_begin()` and
//! `obs_host_graphics_thread_end()` in `obs-nix.c` (Linux and the BSDs). The
//! C reference builds `obs-nix-graphics-thread-reference.c` instead, which
//! leaves the thread at default priority as the C did.

/// Asks for high priority for the calling thread, from a helper thread that
/// logs what it got. Returns at once.
#[unsafe(no_mangle)]
pub extern "C" fn obs_nix_graphics_thread_raise_priority() {
    crate::platform::begin_graphics_thread_priority();
}

/// Ends a request that is still waiting and joins its helper.
#[unsafe(no_mangle)]
pub extern "C" fn obs_nix_graphics_thread_end_priority() {
    crate::platform::end_graphics_thread_priority();
}
