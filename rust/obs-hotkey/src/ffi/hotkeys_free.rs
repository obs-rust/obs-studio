//! Private ABI bridge over the storage adapter
//! `libobs/obs-hotkeys-free-fields.c.h`.
use std::ffi::c_void;

use crate::hotkeys_free::{self as core, Registry};

unsafe extern "C" {
    fn obs_hotkeys_free_first_hotkey() -> *mut c_void;
    fn obs_hotkeys_free_remove_hotkey(hotkey: *mut c_void);
    fn obs_hotkeys_free_free_name(hotkey: *mut c_void);
    fn obs_hotkeys_free_free_description(hotkey: *mut c_void);
    fn obs_hotkeys_free_release_registerer(hotkey: *mut c_void);
    fn obs_hotkeys_free_free_hotkey(hotkey: *mut c_void);
    fn obs_hotkeys_free_first_pair() -> *mut c_void;
    fn obs_hotkeys_free_remove_pair(pair: *mut c_void);
    fn obs_hotkeys_free_free_pair(pair: *mut c_void);
    fn obs_hotkeys_free_free_bindings();
    fn obs_hotkeys_free_translation_count() -> usize;
    fn obs_hotkeys_free_has_translation(key: usize) -> bool;
    fn obs_hotkeys_free_clear_translation(key: usize);
}

/// A live `obs_hotkey_t` at the head of the registry.
#[derive(Clone, Copy)]
pub struct Hotkey(*mut c_void);

/// A live `obs_hotkey_pair_t` at the head of the registry.
#[derive(Clone, Copy)]
pub struct Pair(*mut c_void);

struct LiveRegistry;

impl Registry for LiveRegistry {
    type Hotkey = Hotkey;
    type Pair = Pair;
    fn first_hotkey(&mut self) -> Option<Hotkey> {
        // SAFETY: the core exists for the whole teardown.
        let hotkey = unsafe { obs_hotkeys_free_first_hotkey() };
        (!hotkey.is_null()).then_some(Hotkey(hotkey))
    }
    fn remove_hotkey(&mut self, hotkey: Hotkey) {
        // SAFETY: first_hotkey returned this registered entry.
        unsafe { obs_hotkeys_free_remove_hotkey(hotkey.0) }
    }
    fn free_name(&mut self, hotkey: Hotkey) {
        // SAFETY: a live detached hotkey; its name is freed once.
        unsafe { obs_hotkeys_free_free_name(hotkey.0) }
    }
    fn free_description(&mut self, hotkey: Hotkey) {
        // SAFETY: a live detached hotkey; its description is freed once.
        unsafe { obs_hotkeys_free_free_description(hotkey.0) }
    }
    fn release_registerer(&mut self, hotkey: Hotkey) {
        // SAFETY: a live detached hotkey; its registerer is released once.
        unsafe { obs_hotkeys_free_release_registerer(hotkey.0) }
    }
    fn free_hotkey(&mut self, hotkey: Hotkey) {
        // SAFETY: the detached hotkey is not used again; libobs's own bfree
        // frees it, as its bzalloc made it.
        unsafe { obs_hotkeys_free_free_hotkey(hotkey.0) }
    }
    fn first_pair(&mut self) -> Option<Pair> {
        // SAFETY: the core exists for the whole teardown.
        let pair = unsafe { obs_hotkeys_free_first_pair() };
        (!pair.is_null()).then_some(Pair(pair))
    }
    fn remove_pair(&mut self, pair: Pair) {
        // SAFETY: first_pair returned this registered entry.
        unsafe { obs_hotkeys_free_remove_pair(pair.0) }
    }
    fn free_pair(&mut self, pair: Pair) {
        // SAFETY: the detached pair is not used again.
        unsafe { obs_hotkeys_free_free_pair(pair.0) }
    }
    fn free_bindings(&mut self) {
        // SAFETY: da_free leaves an empty bindings array.
        unsafe { obs_hotkeys_free_free_bindings() }
    }
    fn translation_count(&self) -> usize {
        // SAFETY: a constant.
        unsafe { obs_hotkeys_free_translation_count() }
    }
    fn has_translation(&self, key: usize) -> bool {
        // SAFETY: the core passes only keys below translation_count.
        unsafe { obs_hotkeys_free_has_translation(key) }
    }
    fn clear_translation(&mut self, key: usize) {
        // SAFETY: a key below translation_count holding a translation.
        unsafe { obs_hotkeys_free_clear_translation(key) }
    }
}

/// Tear the registry down.
///
/// # Safety
/// The core exists and the hotkey thread has stopped, as at shutdown.
pub unsafe fn hotkeys_free() {
    core::free_all(&mut LiveRegistry);
}

/// `obs_hotkeys_free()` (obs-internal.h).
///
/// # Safety
/// The core exists and the hotkey thread has stopped.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_hotkeys_free() {
    // SAFETY: forwarded caller contract.
    unsafe { hotkeys_free() }
}
