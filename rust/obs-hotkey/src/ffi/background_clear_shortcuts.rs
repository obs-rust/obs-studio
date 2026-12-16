//! Private ABI bridge over the storage adapter
//! `libobs/obs-hotkey-background-clear-shortcuts-fields.c.h`.
use crate::background_clear_shortcuts::{self as clear, Shortcuts};
use core::ffi::{c_char, c_void};
use obs_util::ffi::darray::bfree;

/// `struct obs_hotkeys_background`, opaque here.
#[repr(C)]
pub struct Background {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn obs_hotkey_background_clear_shortcuts_count(background: *mut Background) -> usize;
    fn obs_hotkey_background_clear_shortcuts_trigger(
        background: *mut Background,
        index: usize,
    ) -> *mut c_char;
    fn obs_hotkey_background_clear_shortcuts_empty(background: *mut Background);
}

struct LiveShortcuts(*mut Background);

impl Shortcuts for LiveShortcuts {
    type Trigger = *mut c_char;
    fn count(&self) -> usize {
        // SAFETY: the caller passes a live background under the hotkey mutex.
        unsafe { obs_hotkey_background_clear_shortcuts_count(self.0) }
    }
    fn trigger(&self, index: usize) -> *mut c_char {
        // SAFETY: as above; the core passes only indices below count().
        unsafe { obs_hotkey_background_clear_shortcuts_trigger(self.0, index) }
    }
    fn free(&mut self, trigger: *mut c_char) {
        // SAFETY: the trigger is a bmalloc'd string the entry owns (or null),
        // freed once: the array is emptied before anyone reads it again.
        unsafe { bfree(trigger.cast::<c_void>()) }
    }
    fn empty(&mut self) {
        // SAFETY: as in count().
        unsafe { obs_hotkey_background_clear_shortcuts_empty(self.0) }
    }
}

/// `obs_hotkeys_background_clear_shortcuts()` (`obs-internal.h`, not
/// exported): free every shortcut's trigger and empty the array, keeping its
/// storage.
///
/// # Safety
/// `background` is a live `struct obs_hotkeys_background` whose triggers are
/// bmalloc'd or null, and the caller holds the hotkey mutex (or owns it alone).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_hotkeys_background_clear_shortcuts(background: *mut Background) {
    clear::clear_shortcuts(&mut LiveShortcuts(background));
}
