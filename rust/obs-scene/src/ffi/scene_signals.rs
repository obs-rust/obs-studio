//! The fixed-calldata scene signals over the private adapter
//! `libobs/obs-scenes-signals-fields.c.h`, which keeps the item's `parent`
//! field, the fixed calldata on its own stack and `signal_parent()` in C. No
//! layout is mirrored: the scenes and items stay opaque.
use core::ffi::{CStr, c_char, c_void};

use crate::scene_signals::{self, Signals};

unsafe extern "C" {
    fn obs_scene_signals_parent(item: *mut c_void) -> *mut c_void;
    fn obs_scene_signals_signal_parent(scene: *mut c_void, command: *const c_char);
    fn obs_scene_signals_signal_parent_item(
        scene: *mut c_void,
        command: *const c_char,
        item: *mut c_void,
    );
}

/// The adapter.
struct Live;

// SAFETY (every call): the item and scene are the ones the caller passed,
// live in a started libobs, as in the original; nothing is checked here,
// as the original checks nothing.
impl Signals for Live {
    type Scene = *mut c_void;
    type Item = *mut c_void;

    fn parent(&mut self, item: *mut c_void) -> *mut c_void {
        // SAFETY: see the impl.
        unsafe { obs_scene_signals_parent(item) }
    }

    fn signal_parent(&mut self, scene: *mut c_void, command: &'static CStr) {
        // SAFETY: see the impl; the command is a static C string.
        unsafe { obs_scene_signals_signal_parent(scene, command.as_ptr()) }
    }

    fn signal_parent_item(
        &mut self,
        scene: *mut c_void,
        command: &'static CStr,
        item: *mut c_void,
    ) {
        // SAFETY: see the impl; the command is a static C string, and the
        // item is only stored in the calldata.
        unsafe { obs_scene_signals_signal_parent_item(scene, command.as_ptr(), item) }
    }
}

/// `signal_reorder(item)`, the static of `obs-scenes-signals.c.h`. Hidden
/// (`rust-hidden.d`), as the C is static.
///
/// # Safety
/// As the original: `item` is a live scene item of a started libobs whose
/// parent is a live scene (the original reads both without a NULL check).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_signal_reorder_run(item: *mut c_void) {
    scene_signals::signal_reorder(&mut Live, item);
}

/// `signal_refresh(scene)`. Hidden, as the C is static.
///
/// # Safety
/// As the original: `scene` is a live scene of a started libobs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_signal_refresh_run(scene: *mut c_void) {
    scene_signals::signal_refresh(&mut Live, scene);
}

/// `signal_item_remove(parent, item)`. Hidden, as the C is static.
///
/// # Safety
/// As the original: `parent` is a live scene of a started libobs (read
/// without a NULL check); `item` is only passed on in the calldata.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_signal_item_remove_run(parent: *mut c_void, item: *mut c_void) {
    scene_signals::signal_item_remove(&mut Live, parent, item);
}
