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

/// `obs_init_hotkeys()`: stub until the port lands (#6536).
pub fn init_hotkeys<H: Host>(_host: &mut H) -> bool {
    false
}

/// `stop_hotkeys()`: stub until the port lands (#6536).
pub fn stop_hotkeys<H: Host>(_host: &mut H) {}

/// `obs_free_hotkeys()`: stub until the port lands (#6536).
pub fn free_hotkeys<H: Host>(_host: &mut H) {}
