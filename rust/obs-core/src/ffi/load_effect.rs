//! `obs_load_effect()` (#6414). The slot rule is the safe core's
//! ([`crate::load_effect`]); the file lookup is obs-core's own
//! `obs_find_data_file()`, the effect creation obs-graphics'
//! `gs_effect_create_from_file()` and the free obs-util's `bfree()`, each
//! named through [`EffectCalls`] so the Tier 3 probe can run the same shim
//! over recording stand-ins.
use core::ffi::{c_char, c_void};
use core::ptr::{self, NonNull};

use obs_util::ffi::darray::bfree;

use crate::load_effect::{EffectLoader, load_effect};

unsafe extern "C" {
    fn gs_effect_create_from_file(
        file: *const c_char,
        error_string: *mut *mut c_char,
    ) -> *mut c_void;
}

/// The calls `obs_load_effect()` makes besides the slot.
pub trait EffectCalls {
    /// `obs_find_data_file(file)`.
    ///
    /// # Safety
    /// `file` is what the caller of `obs_load_effect()` passed.
    unsafe fn find(&mut self, file: *const c_char) -> *mut c_char;
    /// `gs_effect_create_from_file(filename, NULL)`.
    ///
    /// # Safety
    /// `filename` is what [`EffectCalls::find`] returned, maybe NULL.
    unsafe fn create(&mut self, filename: *const c_char) -> *mut c_void;
    /// `bfree(filename)`.
    ///
    /// # Safety
    /// `filename` is what [`EffectCalls::find`] returned, freed once.
    unsafe fn free(&mut self, filename: *mut c_char);
}

/// The production calls.
struct Libobs;

impl EffectCalls for Libobs {
    unsafe fn find(&mut self, file: *const c_char) -> *mut c_char {
        // SAFETY: the caller's file name, passed through as the original does.
        unsafe { super::find_data_file::obs_find_data_file(file) }
    }
    unsafe fn create(&mut self, filename: *const c_char) -> *mut c_void {
        // SAFETY: the found name or NULL, with no error string, as the
        // original passes them.
        unsafe { gs_effect_create_from_file(filename, ptr::null_mut()) }
    }
    unsafe fn free(&mut self, filename: *mut c_char) {
        // SAFETY: the found name (bmalloc'd, or NULL), freed once.
        unsafe { bfree(filename.cast()) }
    }
}

/// One call's slot, file and calls.
struct Slot<'a, C> {
    calls: &'a mut C,
    effect: *mut *mut c_void,
    file: *const c_char,
}

impl<C: EffectCalls> EffectLoader for Slot<'_, C> {
    type Name = *mut c_char;
    type Effect = NonNull<c_void>;
    fn slot(&mut self) -> Option<NonNull<c_void>> {
        // SAFETY: the caller's slot, readable as the original requires.
        NonNull::new(unsafe { *self.effect })
    }
    fn find(&mut self) -> *mut c_char {
        // SAFETY: the caller's file name.
        unsafe { self.calls.find(self.file) }
    }
    fn create(&mut self, name: &*mut c_char) -> Option<NonNull<c_void>> {
        // SAFETY: the name find just returned.
        NonNull::new(unsafe { self.calls.create(*name) })
    }
    fn store(&mut self, effect: Option<NonNull<c_void>>) {
        // SAFETY: the caller's slot, writable as the original requires.
        unsafe { *self.effect = effect.map_or(ptr::null_mut(), NonNull::as_ptr) }
    }
    fn free(&mut self, name: *mut c_char) {
        // SAFETY: the name find returned, freed once.
        unsafe { self.calls.free(name) }
    }
}

/// `obs_load_effect()` over the given calls.
///
/// # Safety
/// `effect` is a readable and writable slot; `file` is what the calls' find
/// accepts.
pub unsafe fn obs_load_effect_with<C: EffectCalls>(
    calls: &mut C,
    effect: *mut *mut c_void,
    file: *const c_char,
) -> *mut c_void {
    load_effect(&mut Slot {
        calls,
        effect,
        file,
    })
    .map_or(ptr::null_mut(), NonNull::as_ptr)
}

/// # Safety
/// `effect` is a readable and writable slot and `file` a terminated string,
/// as the original requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_load_effect(
    effect: *mut *mut c_void,
    file: *const c_char,
) -> *mut c_void {
    // SAFETY: the caller's contract, passed through.
    unsafe { obs_load_effect_with(&mut Libobs, effect, file) }
}
