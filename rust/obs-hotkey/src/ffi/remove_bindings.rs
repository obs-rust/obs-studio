//! Private ABI bridge over the storage adapter
//! `libobs/obs-hotkey-remove-bindings-fields.c.h`.
use crate::remove_bindings::{self as core, Bindings};

unsafe extern "C" {
    fn obs_hotkey_remove_bindings_count() -> usize;
    fn obs_hotkey_remove_bindings_id(index: usize) -> usize;
    fn obs_hotkey_remove_bindings_pressed(index: usize) -> bool;
    fn obs_hotkey_remove_bindings_release(index: usize);
    fn obs_hotkey_remove_bindings_move(from: usize, to: usize);
    fn obs_hotkey_remove_bindings_truncate(len: usize);
}

struct LiveBindings;

impl Bindings for LiveBindings {
    fn count(&self) -> usize {
        // SAFETY: the caller holds the hotkey mutex over a live core.
        unsafe { obs_hotkey_remove_bindings_count() }
    }
    fn hotkey_id(&self, index: usize) -> usize {
        // SAFETY: the core passes only indices below count().
        unsafe { obs_hotkey_remove_bindings_id(index) }
    }
    fn pressed(&self, index: usize) -> bool {
        // SAFETY: as above.
        unsafe { obs_hotkey_remove_bindings_pressed(index) }
    }
    fn release(&mut self, index: usize) {
        // SAFETY: as above; the core reads the array again afterwards.
        unsafe { obs_hotkey_remove_bindings_release(index) }
    }
    fn move_binding(&mut self, from: usize, to: usize) {
        // SAFETY: both indices are below count(); no callback runs meanwhile.
        unsafe { obs_hotkey_remove_bindings_move(from, to) }
    }
    fn truncate(&mut self, len: usize) {
        // SAFETY: len is at most the current count.
        unsafe { obs_hotkey_remove_bindings_truncate(len) }
    }
}

/// Remove every binding of `id`, releasing pressed ones first.
///
/// # Safety
/// The core exists and the caller holds the hotkey mutex.
pub unsafe fn remove_bindings(id: usize) -> bool {
    core::remove_bindings(&mut LiveBindings, id)
}

/// `obs_hotkey_seam_remove_bindings()` (`obs-hotkey-seam.h`, private).
///
/// # Safety
/// The core exists and the caller holds the hotkey mutex.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_hotkey_seam_remove_bindings(id: usize) -> bool {
    // SAFETY: forwarded caller contract.
    unsafe { remove_bindings(id) }
}
