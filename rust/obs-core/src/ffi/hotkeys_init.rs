//! `obs_init_hotkeys()`, `stop_hotkeys()` and `obs_free_hotkeys()` (#6536)
//! over the private adapters of `libobs/obs-core-hotkeys-init-fields.c.h`:
//! the core's hotkey state, its mutex, events and thread, the platform layer
//! and the registered hotkeys stay C. The order, the early returns and the
//! default strings are the safe core's ([`crate::hotkeys_init`]).
//!
//! All three were `static` in `obs.c.h` and are reached only from inside
//! libobs (`obs_init()`, `obs_shutdown()`), so the shims stay hidden
//! (`libobs/cmake/rust-hidden.d`).
use core::ffi::c_char;

use crate::hotkeys_init::{self as hotkeys, Host, Strings};

unsafe extern "C" {
    fn obs_core_hotkeys_init_reset_fields();
    fn obs_core_hotkeys_init_set_strings(
        mute: *const c_char,
        unmute: *const c_char,
        push_to_mute: *const c_char,
        push_to_talk: *const c_char,
        sceneitem_show: *const c_char,
        sceneitem_hide: *const c_char,
    );
    fn obs_core_hotkeys_init_mutex() -> bool;
    fn obs_core_hotkeys_init_platform() -> bool;
    fn obs_core_hotkeys_init_stop_event() -> bool;
    fn obs_core_hotkeys_init_ready_event() -> bool;
    fn obs_core_hotkeys_init_start_thread() -> bool;
    fn obs_core_hotkeys_init_destroy_ready_event();
    fn obs_core_hotkeys_init_wait_ready();
    fn obs_core_hotkeys_init_set_strict_modifiers();
    fn obs_core_hotkeys_init_set_thread_initialized(initialized: bool);
    fn obs_core_hotkeys_init_thread_initialized() -> bool;
    fn obs_core_hotkeys_init_signal_stop();
    fn obs_core_hotkeys_init_join_thread();
    fn obs_core_hotkeys_init_destroy_stop_event();
    fn obs_core_hotkeys_init_free_registered();
    fn obs_core_hotkeys_init_free_strings();
    fn obs_core_hotkeys_init_free_name_map();
    fn obs_core_hotkeys_init_free_platform();
    fn obs_core_hotkeys_init_free_background();
    fn obs_core_hotkeys_init_destroy_mutex();
}

/// The adapters on the live core.
struct Adapters;

// SAFETY (every method): one step of the C original through its private
// adapter, on the initialized core the shims' callers guarantee, in the
// original's order (so each event, the thread and the mutex exist whenever a
// step uses them).
impl Host for Adapters {
    fn reset_fields(&mut self) {
        // SAFETY: plain stores into the core's hotkey state.
        unsafe { obs_core_hotkeys_init_reset_fields() }
    }
    fn set_strings(&mut self, strings: &Strings<'_>) {
        // SAFETY: six NUL-terminated strings the adapter copies.
        unsafe {
            obs_core_hotkeys_init_set_strings(
                strings.mute.as_ptr(),
                strings.unmute.as_ptr(),
                strings.push_to_mute.as_ptr(),
                strings.push_to_talk.as_ptr(),
                strings.sceneitem_show.as_ptr(),
                strings.sceneitem_hide.as_ptr(),
            )
        }
    }
    fn init_mutex(&mut self) -> bool {
        // SAFETY: the core's own mutex, not yet initialized.
        unsafe { obs_core_hotkeys_init_mutex() }
    }
    fn init_platform(&mut self) -> bool {
        // SAFETY: asked after the mutex exists, as the platform needs.
        unsafe { obs_core_hotkeys_init_platform() }
    }
    fn init_stop_event(&mut self) -> bool {
        // SAFETY: the core's own event slot.
        unsafe { obs_core_hotkeys_init_stop_event() }
    }
    fn init_ready_event(&mut self) -> bool {
        // SAFETY: as above.
        unsafe { obs_core_hotkeys_init_ready_event() }
    }
    fn start_thread(&mut self) -> bool {
        // SAFETY: asked only once both events exist.
        unsafe { obs_core_hotkeys_init_start_thread() }
    }
    fn destroy_ready_event(&mut self) {
        // SAFETY: the core's ready event: made by init, or NULL, which
        // os_event_destroy() accepts.
        unsafe { obs_core_hotkeys_init_destroy_ready_event() }
    }
    fn wait_ready(&mut self) {
        // SAFETY: asked only after the thread started on this event.
        unsafe { obs_core_hotkeys_init_wait_ready() }
    }
    fn set_strict_modifiers(&mut self) {
        // SAFETY: one bool of the core's hotkey state.
        unsafe { obs_core_hotkeys_init_set_strict_modifiers() }
    }
    fn set_thread_initialized(&mut self, initialized: bool) {
        // SAFETY: as above.
        unsafe { obs_core_hotkeys_init_set_thread_initialized(initialized) }
    }
    fn thread_initialized(&mut self) -> bool {
        // SAFETY: as above.
        unsafe { obs_core_hotkeys_init_thread_initialized() }
    }
    fn signal_stop(&mut self) {
        // SAFETY: asked only for a started thread, whose stop event exists.
        unsafe { obs_core_hotkeys_init_signal_stop() }
    }
    fn join_thread(&mut self) {
        // SAFETY: asked only for a started thread, once.
        unsafe { obs_core_hotkeys_init_join_thread() }
    }
    fn destroy_stop_event(&mut self) {
        // SAFETY: the core's stop event or NULL, which os_event_destroy()
        // accepts.
        unsafe { obs_core_hotkeys_init_destroy_stop_event() }
    }
    fn free_registered(&mut self) {
        // SAFETY: the core's own hotkeys, the thread no longer running.
        unsafe { obs_core_hotkeys_init_free_registered() }
    }
    fn free_strings(&mut self) {
        // SAFETY: the core's own strings, as the original frees them.
        unsafe { obs_core_hotkeys_init_free_strings() }
    }
    fn free_name_map(&mut self) {
        // SAFETY: the core's own name map.
        unsafe { obs_core_hotkeys_init_free_name_map() }
    }
    fn free_platform(&mut self) {
        // SAFETY: the core's own platform state.
        unsafe { obs_core_hotkeys_init_free_platform() }
    }
    fn free_background(&mut self) {
        // SAFETY: the core's own background shortcuts.
        unsafe { obs_core_hotkeys_init_free_background() }
    }
    fn destroy_mutex(&mut self) {
        // SAFETY: the core's mutex, after every user of it is gone.
        unsafe { obs_core_hotkeys_init_destroy_mutex() }
    }
}

/// Starts the core's hotkeys.
///
/// # Safety
/// As for the C function: the core is live with its hotkey state zeroed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_init_hotkeys() -> bool {
    hotkeys::init_hotkeys(&mut Adapters)
}

/// Stops the hotkey thread and frees the registered hotkeys.
///
/// # Safety
/// As for the C function: the core is live and its hotkeys were started.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn stop_hotkeys() {
    hotkeys::stop_hotkeys(&mut Adapters);
}

/// Frees the core's hotkey state.
///
/// # Safety
/// As for the C function: the core is live and its hotkeys were stopped.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_free_hotkeys() {
    hotkeys::free_hotkeys(&mut Adapters);
}
