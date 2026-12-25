//! `detach_sceneitem()` and `attach_sceneitem()` over the private adapter
//! `libobs/obs-scenes-item-link-fields.c.h`, which keeps the items' `prev`,
//! `next` and `parent` and the scenes' `first_item` in C. No layout is
//! mirrored: the scenes and items stay opaque.
use super::item_parent_getter::parent_field;
use crate::item_link::{self, ItemLink};
use core::ffi::c_void;
use core::ptr::NonNull;
use core::sync::atomic::Ordering;

unsafe extern "C" {
    fn obs_scene_item_link_prev(item: *const c_void) -> *mut c_void;
    fn obs_scene_item_link_next(item: *const c_void) -> *mut c_void;
    fn obs_scene_item_link_parent(item: *const c_void) -> *mut c_void;
    fn obs_scene_item_link_first_item(scene: *const c_void) -> *mut c_void;
    fn obs_scene_item_link_set_prev(item: *mut c_void, prev: *mut c_void);
    fn obs_scene_item_link_set_next(item: *mut c_void, next: *mut c_void);
    fn obs_scene_item_link_leave(item: *mut c_void, parent: *mut c_void);
    fn obs_scene_item_link_set_first_item(scene: *mut c_void, item: *mut c_void);
}

/// A scene.
#[derive(Clone, Copy)]
struct Scene(*mut c_void);

/// A scene item.
#[derive(Clone, Copy)]
struct Item(*mut c_void);

/// `item->parent = parent`; the scene the item leaves, if any, gets a new
/// list generation. The store is atomic: another thread can look at the parent
/// without the scene's lock (`item_parent_getter::peek`, #7738).
///
/// # Safety
/// A live item, in a scene whose full lock is held or in none, and a live
/// scene or NULL.
pub(super) unsafe fn store_parent(item: NonNull<c_void>, parent: *mut c_void) {
    // SAFETY: the caller's; C reads the item's scene, which is locked.
    unsafe {
        obs_scene_item_link_leave(item.as_ptr(), parent);
        parent_field(item).store(parent, Ordering::Release);
    }
}

/// The adapter.
struct Live;

fn item(ptr: *mut c_void) -> Option<Item> {
    (!ptr.is_null()).then_some(Item(ptr))
}

fn raw(item: Option<Item>) -> *mut c_void {
    item.map_or(core::ptr::null_mut(), |i| i.0)
}

// SAFETY (every call below): the items and scenes are the live ones the
// caller passed or ones just read from their list fields, as the original
// dereferences them.
impl ItemLink for Live {
    type Scene = Scene;
    type Item = Item;

    fn prev(&mut self, it: Item) -> Option<Item> {
        // SAFETY: see the impl.
        item(unsafe { obs_scene_item_link_prev(it.0) })
    }

    fn next(&mut self, it: Item) -> Option<Item> {
        // SAFETY: see the impl.
        item(unsafe { obs_scene_item_link_next(it.0) })
    }

    fn parent(&mut self, it: Item) -> Scene {
        // SAFETY: see the impl.
        Scene(unsafe { obs_scene_item_link_parent(it.0) })
    }

    fn first_item(&mut self, scene: Scene) -> Option<Item> {
        // SAFETY: see the impl.
        item(unsafe { obs_scene_item_link_first_item(scene.0) })
    }

    fn set_prev(&mut self, it: Item, prev: Option<Item>) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_link_set_prev(it.0, raw(prev)) }
    }

    fn set_next(&mut self, it: Item, next: Option<Item>) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_link_set_next(it.0, raw(next)) }
    }

    fn set_parent(&mut self, it: Item, parent: Option<Scene>) {
        if let Some(it) = NonNull::new(it.0) {
            // SAFETY: see the impl.
            unsafe { store_parent(it, parent.map_or(core::ptr::null_mut(), |s| s.0)) }
        }
    }

    fn set_first_item(&mut self, scene: Scene, it: Option<Item>) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_link_set_first_item(scene.0, raw(it)) }
    }
}

/// `detach_sceneitem(item)`: hidden (`rust-hidden.d`); the static
/// `detach_sceneitem()` of `obs-scenes-item-link-fields.c.h` calls it for
/// the reorder, group add/remove, ungroup, insert-group and remove paths.
///
/// # Safety
/// `item` must be a live scene item whose `prev`, `next` and (with no
/// `prev`) `parent` are NULL or live, as in the original.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_item_detach_run(it: *mut c_void) {
    item_link::detach(&mut Live, Item(it));
}

/// `attach_sceneitem(parent, item, prev)`: hidden (`rust-hidden.d`); the
/// static `attach_sceneitem()` of `obs-scenes-item-link-fields.c.h` calls it
/// for the reorder and group add/remove paths.
///
/// # Safety
/// `parent` must be a live scene, `item` a live scene item and `prev` NULL
/// or a live scene item whose `next` is NULL or live, as in the original.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_item_attach_run(
    parent: *mut c_void,
    it: *mut c_void,
    prev: *mut c_void,
) {
    item_link::attach(&mut Live, Scene(parent), Item(it), item(prev));
}
