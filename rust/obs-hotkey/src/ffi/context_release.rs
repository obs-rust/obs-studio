//! Private ABI bridge over the storage adapter
//! `libobs/obs-hotkey-context-release-fields.c.h`.
use std::ffi::c_void;

use crate::context_release::{self as core, Registry};

unsafe extern "C" {
    fn obs_hotkey_context_release_lock() -> bool;
    fn obs_hotkey_context_release_unlock();
    fn obs_hotkey_context_release_unregister(id: usize);
    fn obs_hotkey_context_release_next_pair_id() -> usize;
    fn obs_hotkey_context_release_find_pair(id: usize) -> *mut c_void;
    fn obs_hotkey_context_release_pair_member(pair: *const c_void, index: usize) -> usize;
    fn obs_hotkey_context_release_remove_pair(pair: *mut c_void);
    fn obs_hotkey_context_release_free_pair(pair: *mut c_void);
    fn obs_hotkey_context_release_hotkey_count(context: *const c_void) -> usize;
    fn obs_hotkey_context_release_hotkey_at(context: *const c_void, index: usize) -> usize;
    fn obs_hotkey_context_release_free_hotkeys(context: *mut c_void);
    fn obs_hotkey_context_release_pair_count(context: *const c_void) -> usize;
    fn obs_hotkey_context_release_pair_at(context: *const c_void, index: usize) -> usize;
    fn obs_hotkey_context_release_free_pairs(context: *mut c_void);
    fn obs_hotkey_context_release_release_data(context: *mut c_void);
}

/// A live `struct obs_context_data`.
#[derive(Clone, Copy)]
pub struct Context(*mut c_void);

/// A live `obs_hotkey_pair_t` found in the registry.
#[derive(Clone, Copy)]
pub struct Pair(*mut c_void);

struct LiveRegistry;

impl Registry for LiveRegistry {
    type Context = Context;
    type Pair = Pair;
    fn lock(&mut self) -> bool {
        // SAFETY: the seam locks the registry, or returns false with no core.
        unsafe { obs_hotkey_context_release_lock() }
    }
    fn unlock(&mut self) {
        // SAFETY: balances the one successful lock above.
        unsafe { obs_hotkey_context_release_unlock() }
    }
    fn unregister(&mut self, id: usize) {
        // SAFETY: the registry lock is held.
        unsafe { obs_hotkey_context_release_unregister(id) }
    }
    fn next_pair_id(&self) -> usize {
        // SAFETY: the registry lock is held, so the core exists.
        unsafe { obs_hotkey_context_release_next_pair_id() }
    }
    fn find_pair(&mut self, id: usize) -> Option<Pair> {
        // SAFETY: the registry lock is held.
        let pair = unsafe { obs_hotkey_context_release_find_pair(id) };
        (!pair.is_null()).then_some(Pair(pair))
    }
    fn pair_member(&self, pair: Pair, index: usize) -> usize {
        // SAFETY: a live pair; the core reads only indexes 0 and 1.
        unsafe { obs_hotkey_context_release_pair_member(pair.0, index) }
    }
    fn remove_pair(&mut self, pair: Pair) {
        // SAFETY: find_pair returned this entry under the same lock.
        unsafe { obs_hotkey_context_release_remove_pair(pair.0) }
    }
    fn free_pair(&mut self, pair: Pair) {
        // SAFETY: the detached pair is not used again; libobs's own bfree
        // frees it, as its bzalloc made it.
        unsafe { obs_hotkey_context_release_free_pair(pair.0) }
    }
    fn hotkey_count(&self, context: Context) -> usize {
        // SAFETY: the caller's context stays live for the whole release.
        unsafe { obs_hotkey_context_release_hotkey_count(context.0) }
    }
    fn hotkey_at(&self, context: Context, index: usize) -> usize {
        // SAFETY: the core passes only indexes below hotkey_count.
        unsafe { obs_hotkey_context_release_hotkey_at(context.0, index) }
    }
    fn free_hotkeys(&mut self, context: Context) {
        // SAFETY: a live context; da_free leaves an empty array.
        unsafe { obs_hotkey_context_release_free_hotkeys(context.0) }
    }
    fn pair_count(&self, context: Context) -> usize {
        // SAFETY: the caller's context stays live for the whole release.
        unsafe { obs_hotkey_context_release_pair_count(context.0) }
    }
    fn pair_at(&self, context: Context, index: usize) -> usize {
        // SAFETY: the core passes only indexes below pair_count.
        unsafe { obs_hotkey_context_release_pair_at(context.0, index) }
    }
    fn free_pairs(&mut self, context: Context) {
        // SAFETY: a live context; da_free leaves an empty array.
        unsafe { obs_hotkey_context_release_free_pairs(context.0) }
    }
    fn release_data(&mut self, context: Context) {
        // SAFETY: a live context owning one reference to its hotkey data.
        unsafe { obs_hotkey_context_release_release_data(context.0) }
    }
}

/// Unregister a pair and both its hotkeys in the already locked registry.
///
/// # Safety
/// The caller holds the hotkey lock, as every C caller does.
pub unsafe fn unregister_pair_call(id: usize) {
    core::unregister_pair(&mut LiveRegistry, id);
}

/// Release a context's hotkeys, pairs and saved hotkey data.
///
/// # Safety
/// `context` is a live `struct obs_context_data` being torn down.
pub unsafe fn context_release(context: *mut c_void) {
    core::release(&mut LiveRegistry, Context(context));
}

/// `obs_hotkey_unregister_pair_call()`, the pair remover the public pair
/// unregister reaches.
///
/// # Safety
/// The caller holds the hotkey lock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_hotkey_unregister_pair_call(id: usize) {
    // SAFETY: forwarded caller contract.
    unsafe { unregister_pair_call(id) }
}

/// `obs_hotkeys_context_release()` (obs-internal.h).
///
/// # Safety
/// `context` is a live `struct obs_context_data` being torn down.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_hotkeys_context_release(context: *mut c_void) {
    // SAFETY: forwarded caller contract.
    unsafe { context_release(context) }
}
