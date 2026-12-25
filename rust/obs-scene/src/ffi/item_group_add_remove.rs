//! `obs_sceneitem_group_add_item` and `obs_sceneitem_group_remove_item` over
//! the private adapter `libobs/obs-sceneitem-group-add-remove-fields.c.h`,
//! which keeps the items' and scenes' fields, the scenes' locks, the
//! recursion check and its warning, the group transforms, the detach and
//! attach, the active-child move, the group resize and the signal in C. No
//! layout is mirrored.
use super::item_parent_getter::peek;
use crate::item_group_add_remove::{self, GroupMove};
use core::ffi::c_void;
use core::ptr::{self, NonNull};

unsafe extern "C" {
    fn obs_sceneitem_group_add_remove_is_group(item: *mut c_void) -> bool;
    fn obs_sceneitem_group_add_remove_group_scene(group: *mut c_void) -> *mut c_void;
    fn obs_sceneitem_group_add_remove_would_recurse(to: *mut c_void, item: *mut c_void) -> bool;
    fn obs_sceneitem_group_add_remove_warn_recurse(item: *mut c_void, group: *mut c_void);
    fn obs_sceneitem_group_add_remove_lock(scene: *mut c_void);
    fn obs_sceneitem_group_add_remove_unlock(scene: *mut c_void);
    fn obs_sceneitem_group_add_remove_remove_transform(group: *mut c_void, item: *mut c_void);
    fn obs_sceneitem_group_add_remove_detach(item: *mut c_void);
    fn obs_sceneitem_group_add_remove_attach(
        parent: *mut c_void,
        item: *mut c_void,
        prev: *mut c_void,
    );
    fn obs_sceneitem_group_add_remove_move_active_child(
        from: *mut c_void,
        to: *mut c_void,
        item: *mut c_void,
    );
    fn obs_sceneitem_group_add_remove_apply_transform(item: *mut c_void, group: *mut c_void);
    fn obs_sceneitem_group_add_remove_resize(group: *mut c_void, scene_resize: bool);
    fn obs_sceneitem_group_add_remove_refresh(scene: *mut c_void);
}

/// A non-NULL scene item.
#[derive(Clone, Copy)]
struct Item(*mut c_void);

/// A scene as the adapter returned it, possibly NULL where the original
/// passes it on unchecked.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Scene(*mut c_void);

/// The adapter.
struct Live;

// SAFETY (every call below): the group and the item are live for the call,
// as the callers of obs_sceneitem_group_add_item() and
// obs_sceneitem_group_remove_item() guarantee, and every scene is one the
// adapter just read from them, passed on unchanged and in the original's
// order, with the same locks held.
impl GroupMove for Live {
    type Item = Item;
    type Scene = Scene;

    fn is_group(&self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_group_add_remove_is_group(item.0) }
    }

    fn has_parent(&self, item: Item) -> bool {
        // SAFETY: see the impl.
        !unsafe { peek(item.0) }.is_null()
    }

    fn parent(&self, item: Item) -> Scene {
        // SAFETY: see the impl.
        Scene(unsafe { peek(item.0) })
    }

    fn group_scene(&self, group: Item) -> Scene {
        // SAFETY: see the impl; the group item is a group.
        Scene(unsafe { obs_sceneitem_group_add_remove_group_scene(group.0) })
    }

    fn would_recurse(&self, to: Scene, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_group_add_remove_would_recurse(to.0, item.0) }
    }

    fn warn_recurse(&self, item: Item, group: Item) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_group_add_remove_warn_recurse(item.0, group.0) }
    }

    fn lock(&self, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_group_add_remove_lock(scene.0) }
    }

    fn unlock(&self, scene: Scene) {
        // SAFETY: see the impl; the scene is one locked.
        unsafe { obs_sceneitem_group_add_remove_unlock(scene.0) }
    }

    fn remove_group_transform(&self, group: Item, item: Item) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_group_add_remove_remove_transform(group.0, item.0) }
    }

    fn detach(&self, item: Item) {
        // SAFETY: see the impl; both scenes are locked.
        unsafe { obs_sceneitem_group_add_remove_detach(item.0) }
    }

    fn attach(&self, scene: Scene, item: Item) {
        // SAFETY: see the impl; both scenes are locked; prev NULL, as the
        // original passes.
        unsafe { obs_sceneitem_group_add_remove_attach(scene.0, item.0, ptr::null_mut()) }
    }

    fn move_active_child(&self, from: Scene, to: Scene, item: Item) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_group_add_remove_move_active_child(from.0, to.0, item.0) }
    }

    fn apply_group_transform(&self, item: Item, group: Item) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_group_add_remove_apply_transform(item.0, group.0) }
    }

    fn resize_group(&self, group: Item) {
        // SAFETY: see the impl; both scenes are locked, as resize_group()
        // assumes; false, as the original passes.
        unsafe { obs_sceneitem_group_add_remove_resize(group.0, false) }
    }

    fn signal_refresh(&self, scene: Scene) {
        // SAFETY: see the impl; the scene is the group's parent read before
        // the move, as the original keeps it.
        unsafe { obs_sceneitem_group_add_remove_refresh(scene.0) }
    }
}

fn nonnull_item(item: *mut c_void) -> Option<Item> {
    NonNull::new(item).map(|item| Item(item.as_ptr()))
}

/// `obs_sceneitem_group_add_item(group, item)`. `EXPORT` in `obs.h`
/// (`rust-exports.d`).
///
/// # Safety
/// As the original: `group` and `item` are each NULL or a live scene item.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_sceneitem_group_add_item(group: *mut c_void, item: *mut c_void) {
    item_group_add_remove::add_item(&Live, nonnull_item(group), nonnull_item(item));
}

/// `obs_sceneitem_group_remove_item(group, item)`. `EXPORT` in `obs.h`
/// (`rust-exports.d`).
///
/// # Safety
/// As [`obs_sceneitem_group_add_item`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_sceneitem_group_remove_item(group: *mut c_void, item: *mut c_void) {
    item_group_add_remove::remove_item(&Live, nonnull_item(group), nonnull_item(item));
}
