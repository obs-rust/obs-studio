//! `remove_all_items()` over the private adapter
//! `libobs/obs-scenes-remove-all-items-fields.c.h`, which keeps the scene's
//! and items' fields, the full lock, `obs_sceneitem_remove_internal()` and
//! `obs_sceneitem_release()` in C. No layout is mirrored: the scene and the
//! items stay opaque.
use crate::remove_all_items::{self, RemoveAllItems};
use core::ffi::c_void;

unsafe extern "C" {
    fn obs_scene_remove_all_items_full_lock(scene: *mut c_void);
    fn obs_scene_remove_all_items_full_unlock(scene: *mut c_void);
    fn obs_scene_remove_all_items_first_item(scene: *const c_void) -> *mut c_void;
    fn obs_scene_remove_all_items_next(item: *const c_void) -> *mut c_void;
    fn obs_scene_remove_all_items_remove_internal(item: *mut c_void);
    fn obs_scene_remove_all_items_release(item: *mut c_void);
}

/// The scene being emptied.
#[derive(Clone, Copy)]
struct Scene(*mut c_void);

/// An item of the scene's list, as the adapter read it.
#[derive(Clone, Copy)]
struct Item(*mut c_void);

fn non_null(ptr: *mut c_void) -> Option<Item> {
    (!ptr.is_null()).then_some(Item(ptr))
}

/// The adapter.
struct Live;

// SAFETY (every call below): the scene is the live one the caller passed;
// every item is one the adapter just read from its list under the full
// lock, passed on unchanged and in the original's order, and released once,
// after the unlock, with the reference the list held.
impl RemoveAllItems for Live {
    type Scene = Scene;
    type Item = Item;

    fn full_lock(&mut self, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_scene_remove_all_items_full_lock(scene.0) }
    }

    fn full_unlock(&mut self, scene: Scene) {
        // SAFETY: see the impl; the core took the lock.
        unsafe { obs_scene_remove_all_items_full_unlock(scene.0) }
    }

    fn first_item(&mut self, scene: Scene) -> Option<Item> {
        // SAFETY: see the impl.
        non_null(unsafe { obs_scene_remove_all_items_first_item(scene.0) })
    }

    fn next(&mut self, item: Item) -> Option<Item> {
        // SAFETY: see the impl; the core reads it before the unlink.
        non_null(unsafe { obs_scene_remove_all_items_next(item.0) })
    }

    fn remove_internal(&mut self, item: Item) {
        // SAFETY: see the impl; the item's next was read first.
        unsafe { obs_scene_remove_all_items_remove_internal(item.0) }
    }

    fn release(&mut self, item: Item) {
        // SAFETY: see the impl; the item was unlinked and is released once.
        unsafe { obs_scene_remove_all_items_release(item.0) }
    }
}

/// `remove_all_items(scene)`: hidden (`rust-hidden.d`); the static
/// `remove_all_items()` of `obs-scenes-remove-all-items-fields.c.h` calls it
/// for `scene_destroy()` and `scene_load()`.
///
/// # Safety
/// `scene` must be a live `struct obs_scene` whose item list holds one
/// reference per item, as in the original.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_remove_all_items(scene: *mut c_void) {
    remove_all_items::remove_all_items(&mut Live, Scene(scene));
}
