//! `obs_sceneitem_remove_internal()` over the private adapter
//! `libobs/obs-sceneitem-remove-internal-fields.c.h`, which keeps the item's
//! fields, `detach_sceneitem()`, `signal_item_remove()`,
//! `obs_sceneitem_select()`, `obs_sceneitem_set_visibility()` and
//! `obs_sceneitem_set_transition()` in C. No layout is mirrored: the item and
//! its scene stay opaque.
use crate::item_remove_internal::{self, RemoveInternal};
use core::ffi::c_void;

unsafe extern "C" {
    fn obs_sceneitem_remove_internal_parent(item: *const c_void) -> *mut c_void;
    fn obs_sceneitem_remove_internal_set_removed(item: *mut c_void);
    fn obs_sceneitem_remove_internal_select(item: *mut c_void, select: bool);
    fn obs_sceneitem_remove_internal_set_visibility(item: *mut c_void, visible: bool);
    fn obs_sceneitem_remove_internal_detach(item: *mut c_void);
    fn obs_sceneitem_remove_internal_signal(parent: *mut c_void, item: *mut c_void);
    fn obs_sceneitem_remove_internal_clear_transition(item: *mut c_void, show: bool);
}

/// The item's parent, as the adapter read it before the detach.
#[derive(Clone, Copy)]
struct Scene(*mut c_void);

/// The item being unlinked.
#[derive(Clone, Copy)]
struct Item(*mut c_void);

/// The adapter.
struct Live;

// SAFETY (every call below): the item is the live one the caller passed, in
// its parent's list, with the scene's full lock held by the caller; the
// parent is the one the adapter read from it first, passed on unchanged, as
// the original does.
impl RemoveInternal for Live {
    type Scene = Scene;
    type Item = Item;

    fn parent(&mut self, item: Item) -> Scene {
        // SAFETY: see the impl.
        Scene(unsafe { obs_sceneitem_remove_internal_parent(item.0) })
    }

    fn set_removed(&mut self, item: Item) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_remove_internal_set_removed(item.0) }
    }

    fn select(&mut self, item: Item, selected: bool) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_remove_internal_select(item.0, selected) }
    }

    fn set_visibility(&mut self, item: Item, visible: bool) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_remove_internal_set_visibility(item.0, visible) }
    }

    fn detach(&mut self, item: Item) {
        // SAFETY: see the impl; the item is still in its parent's list.
        unsafe { obs_sceneitem_remove_internal_detach(item.0) }
    }

    fn signal_item_remove(&mut self, parent: Scene, item: Item) {
        // SAFETY: see the impl; the parent was read before the detach.
        unsafe { obs_sceneitem_remove_internal_signal(parent.0, item.0) }
    }

    fn clear_transition(&mut self, item: Item, show: bool) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_remove_internal_clear_transition(item.0, show) }
    }
}

/// `obs_sceneitem_remove_internal(item)`: hidden (`rust-hidden.d`); the
/// static `obs_sceneitem_remove_internal()` of
/// `obs-sceneitem-remove-internal-fields.c.h` calls it for
/// `obs_sceneitem_remove()`, `remove_all_items()` and
/// `update_transforms_and_prune_sources()`.
///
/// # Safety
/// `item` must be a live `struct obs_scene_item` in its parent's list, with
/// the parent's full lock held, as in the original.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_sceneitem_remove_internal_run(item: *mut c_void) {
    item_remove_internal::remove_internal(&mut Live, Item(item));
}
