//! The functions of `media-playback/control.h`, which `media.c.h` and
//! `cache.c.h` call in the hybrid build with the media's or the cache's mutex
//! held; see [`crate::control`].
//!
//! # Safety
//!
//! Every function takes a pointer to the `struct mp_media_control` of a live
//! `struct mp_media` or `struct mp_cache`, valid for the call and not used by
//! another thread during it: `media.c.h` and `cache.c.h` hold their mutex
//! around each call.

use crate::control::{Control, Reset, Turn};

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_control_play(c: *mut Control, looping: bool, reconnecting: bool) {
    // SAFETY: the module's contract.
    unsafe { &mut *c }.play(looping, reconnecting);
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_control_stop(c: *mut Control) {
    // SAFETY: the module's contract.
    unsafe { &mut *c }.stop();
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_control_play_pause(c: *mut Control, pause: bool) {
    // SAFETY: the module's contract.
    unsafe { &mut *c }.play_pause(pause);
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_control_seek(c: *mut Control, pos_ms: i64) {
    // SAFETY: the module's contract.
    unsafe { &mut *c }.seek(pos_ms);
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_control_preload_frame(c: *mut Control) {
    // SAFETY: the module's contract.
    unsafe { &mut *c }.preload_frame();
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_control_kill(c: *mut Control) {
    // SAFETY: the module's contract.
    unsafe { &mut *c }.kill();
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_control_take(c: *mut Control) -> Turn {
    // SAFETY: the module's contract.
    unsafe { &mut *c }.take()
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_control_begin_reset(c: *mut Control) -> Reset {
    // SAFETY: the module's contract.
    unsafe { &mut *c }.begin_reset()
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_control_stop_superseded(c: *const Control) -> bool {
    // SAFETY: the module's contract.
    unsafe { &*c }.stop_superseded()
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_control_end(c: *mut Control) -> bool {
    // SAFETY: the module's contract.
    unsafe { &mut *c }.end()
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_control_interrupted(c: *const Control) -> bool {
    // SAFETY: the module's contract.
    unsafe { &*c }.interrupted()
}
