//! Safe core of `libobs/obs-core-hotkeys-init.c.h`: `obs_init_hotkeys()`,
//! `stop_hotkeys()` and `obs_free_hotkeys()` (#6536).
//!
//! - [`init_hotkeys`]: the empty lists, the core's signals and an unused
//!   name-map token, the six default strings, the recursive mutex before the
//!   platform layer (Wayland's portal thread takes it at once), the platform
//!   layer, the stop and ready events, the hotkey thread, the wait for it to
//!   be ready (the ready event outlives the wait, #684), then strict
//!   modifiers and the started flag.
//! - [`stop_hotkeys`]: the thread stopped and joined when it was started,
//!   both events destroyed, and every registered hotkey freed.
//! - [`free_hotkeys`]: the strings, the name map, the platform state and the
//!   background shortcuts freed, then the mutex destroyed.
//!
//! [`Host`] is the seam: every method is one step of the original, in the
//! order the original took it.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use core::ffi::CStr;

/// The default strings, in the order the original copies them.
pub const MUTE: &CStr = c"Mute";
pub const UNMUTE: &CStr = c"Unmute";
pub const PUSH_TO_MUTE: &CStr = c"Push-to-mute";
pub const PUSH_TO_TALK: &CStr = c"Push-to-talk";
pub const SCENEITEM_SHOW: &CStr = c"Show '%1'";
pub const SCENEITEM_HIDE: &CStr = c"Hide '%1'";

/// The six default strings, stored as `bstrdup()` copies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Strings<'a> {
    pub mute: &'a CStr,
    pub unmute: &'a CStr,
    pub push_to_mute: &'a CStr,
    pub push_to_talk: &'a CStr,
    pub sceneitem_show: &'a CStr,
    pub sceneitem_hide: &'a CStr,
}

/// The original's defaults.
pub const DEFAULT_STRINGS: Strings<'static> = Strings {
    mute: MUTE,
    unmute: UNMUTE,
    push_to_mute: PUSH_TO_MUTE,
    push_to_talk: PUSH_TO_TALK,
    sceneitem_show: SCENEITEM_SHOW,
    sceneitem_hide: SCENEITEM_HIDE,
};

/// The core whose hotkeys are started, stopped and freed: one method per
/// step of the original.
pub trait Host {
    /// `hotkeys = NULL`, `hotkey_pairs = NULL`, `signals = obs->signals`
    /// and an unused `name_map_init_token`.
    fn reset_fields(&mut self);
    /// `bstrdup()` copies of the six strings.
    fn set_strings(&mut self, strings: &Strings<'_>);
    /// `pthread_mutex_init_recursive(&mutex) == 0`.
    fn init_mutex(&mut self) -> bool;
    /// `obs_hotkeys_platform_init()`.
    fn init_platform(&mut self) -> bool;
    /// `os_event_init(&stop_event, OS_EVENT_TYPE_MANUAL) == 0`.
    fn init_stop_event(&mut self) -> bool;
    /// `os_event_init(&ready_event, OS_EVENT_TYPE_MANUAL) == 0`.
    fn init_ready_event(&mut self) -> bool;
    /// `obs_hotkey_thread` started on the ready event; true when it runs.
    fn start_thread(&mut self) -> bool;
    /// `os_event_destroy(ready_event)`, then `ready_event = NULL`.
    fn destroy_ready_event(&mut self);
    /// `os_event_wait(ready_event)`.
    fn wait_ready(&mut self);
    /// `strict_modifiers = true`.
    fn set_strict_modifiers(&mut self);
    /// `hotkey_thread_initialized = initialized`.
    fn set_thread_initialized(&mut self, initialized: bool);

    fn thread_initialized(&mut self) -> bool;
    /// `os_event_signal(stop_event)`.
    fn signal_stop(&mut self);
    /// `pthread_join(hotkey_thread, &ret)`.
    fn join_thread(&mut self);
    /// `os_event_destroy(stop_event)`.
    fn destroy_stop_event(&mut self);
    /// `obs_hotkeys_free()`.
    fn free_registered(&mut self);

    /// The six default strings and `monitor_on` / `monitor_off` freed.
    fn free_strings(&mut self);
    /// `obs_hotkey_name_map_free()`.
    fn free_name_map(&mut self);
    /// `obs_hotkeys_platform_free()`.
    fn free_platform(&mut self);
    /// The background shortcuts cleared, their array and error freed.
    fn free_background(&mut self);
    /// `pthread_mutex_destroy(&mutex)`.
    fn destroy_mutex(&mut self);
}

/// `obs_init_hotkeys()`: true once the hotkey thread is running and ready.
///
/// A failure leaves what was made for [`free_hotkeys`], as the original
/// does; only the ready event of a thread that never started is destroyed.
pub fn init_hotkeys<H: Host>(host: &mut H) -> bool {
    host.reset_fields();
    host.set_strings(&DEFAULT_STRINGS);
    // Before any thread that reads it starts: the hotkey thread polls with
    // it, and the portal thread of the Wayland platform layer injects with
    // it (#7379).
    host.set_strict_modifiers();

    // The mutex must exist before the platform layer initializes: on
    // Wayland it starts a portal thread and keyboard listeners that take it
    // right away.
    if !host.init_mutex() {
        return false;
    }
    if !host.init_platform() || !host.init_stop_event() || !host.init_ready_event() {
        return false;
    }
    if !host.start_thread() {
        host.destroy_ready_event();
        return false;
    }
    // The thread's one-time allocations first. The event outlives the
    // thread: the signalling thread may still be inside its unlock when the
    // wait returns (#684); stop_hotkeys() destroys it after the join.
    host.wait_ready();

    host.set_thread_initialized(true);
    true
}

/// `stop_hotkeys()`: the thread stopped when it was started, both events
/// destroyed, every registered hotkey freed.
pub fn stop_hotkeys<H: Host>(host: &mut H) {
    if host.thread_initialized() {
        host.signal_stop();
        host.join_thread();
        host.set_thread_initialized(false);
    }

    host.destroy_stop_event();
    host.destroy_ready_event();
    host.free_registered();
}

/// `obs_free_hotkeys()`: everything the hotkey state owns released, the
/// mutex last.
pub fn free_hotkeys<H: Host>(host: &mut H) {
    host.free_strings();
    host.free_name_map();
    host.free_platform();
    host.free_background();
    host.destroy_mutex();
}
