//! `obs_sceneitem_group_ungroup` and `obs_sceneitem_group_ungroup2` over the
//! private adapter `libobs/obs-sceneitem-group-ungroup-fields.c.h`, which
//! keeps the items' and scenes' fields, the scenes' locks, the group
//! transforms, the item add and copy, the detach, the signals and the release
//! in C. No layout is mirrored.
use super::item_addref::obs_sceneitem_addref;
use super::item_parent_getter::peek;
use crate::item_ungroup::{self, Ungroup};
use core::ffi::c_void;
use core::ptr::NonNull;

unsafe extern "C" {
    fn obs_sceneitem_group_ungroup_is_group(item: *mut c_void) -> bool;
    fn obs_sceneitem_group_ungroup_subscene(item: *mut c_void) -> *mut c_void;
    fn obs_sceneitem_group_ungroup_first(scene: *mut c_void) -> *mut c_void;
    fn obs_sceneitem_group_ungroup_next(item: *mut c_void) -> *mut c_void;
    fn obs_sceneitem_group_ungroup_source(item: *mut c_void) -> *mut c_void;
    fn obs_sceneitem_group_ungroup_signal_remove(scene: *mut c_void, item: *mut c_void);
    fn obs_sceneitem_group_ungroup_lock(scene: *mut c_void);
    fn obs_sceneitem_group_ungroup_unlock(scene: *mut c_void);
    fn obs_sceneitem_group_ungroup_remove_transform(group: *mut c_void, item: *mut c_void);
    fn obs_sceneitem_group_ungroup_add(
        scene: *mut c_void,
        source: *mut c_void,
        insert_after: *mut c_void,
        id: i64,
    ) -> *mut c_void;
    fn obs_sceneitem_group_ungroup_copy(
        dst: *mut c_void,
        src: *mut c_void,
        defer_texture_update: bool,
        duplicate_hotkeys: bool,
    );
    fn obs_sceneitem_group_ungroup_apply_transform(item: *mut c_void, group: *mut c_void);
    fn obs_sceneitem_group_ungroup_detach(item: *mut c_void);
    fn obs_sceneitem_group_ungroup_release(item: *mut c_void);
    fn obs_sceneitem_group_ungroup_refresh(scene: *mut c_void);
}

/// A non-NULL scene item as the adapter returned it.
#[derive(Clone, Copy)]
struct Item(*mut c_void);

/// A scene as the adapter returned it.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Scene(*mut c_void);

/// An item's source as the adapter returned it.
#[derive(Clone, Copy)]
struct Source(*mut c_void);

/// The adapter.
struct Live;

// SAFETY (every call below): the group item is live for the call, as the
// caller of obs_sceneitem_group_ungroup() guarantees, and every other item,
// scene and source is one the adapter just read from it, its scenes or their
// lists, or one obs_scene_add_internal() returned, passed on unchanged and
// in the original's order, with the same locks held. The group and
// the items walked are held for the call.
impl Ungroup for Live {
    type Item = Item;
    type Scene = Scene;
    type Source = Source;

    fn is_group(&self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_group_ungroup_is_group(item.0) }
    }

    fn exists(&self, scene: Scene) -> bool {
        !scene.0.is_null()
    }

    fn parent(&self, item: Item) -> Scene {
        // SAFETY: see the impl.
        Scene(unsafe { peek(item.0) })
    }

    fn group_scene(&self, item: Item) -> Scene {
        // SAFETY: see the impl.
        Scene(unsafe { obs_sceneitem_group_ungroup_subscene(item.0) })
    }

    fn signal_item_remove(&self, scene: Scene, item: Item) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_group_ungroup_signal_remove(scene.0, item.0) }
    }

    fn lock(&self, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_group_ungroup_lock(scene.0) }
    }

    fn unlock(&self, scene: Scene) {
        // SAFETY: see the impl; the scene is one locked.
        unsafe { obs_sceneitem_group_ungroup_unlock(scene.0) }
    }

    fn first_item(&self, scene: Scene) -> Option<Item> {
        // SAFETY: see the impl; the group's scene is locked.
        let item = unsafe { obs_sceneitem_group_ungroup_first(scene.0) };
        (!item.is_null()).then_some(Item(item))
    }

    fn next(&self, item: Item) -> Option<Item> {
        // SAFETY: see the impl; the group's scene is locked.
        let next = unsafe { obs_sceneitem_group_ungroup_next(item.0) };
        (!next.is_null()).then_some(Item(next))
    }

    fn source(&self, item: Item) -> Source {
        // SAFETY: see the impl.
        Source(unsafe { obs_sceneitem_group_ungroup_source(item.0) })
    }

    fn remove_group_transform(&self, group: Item, item: Item) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_group_ungroup_remove_transform(group.0, item.0) }
    }

    fn add_internal(&self, scene: Scene, source: Source, insert_after: Item) -> Option<Item> {
        // SAFETY: see the impl; id 0, as the original passes.
        let item = unsafe { obs_sceneitem_group_ungroup_add(scene.0, source.0, insert_after.0, 0) };
        (!item.is_null()).then_some(Item(item))
    }

    fn duplicate_item_data(&self, dst: Item, src: Item) {
        // SAFETY: see the impl; true, true, as the original passes.
        unsafe { obs_sceneitem_group_ungroup_copy(dst.0, src.0, true, true) }
    }

    fn apply_group_transform(&self, item: Item, group: Item) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_group_ungroup_apply_transform(item.0, group.0) }
    }

    fn detach(&self, item: Item) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_group_ungroup_detach(item.0) }
    }

    fn addref(&self, item: Item) {
        // SAFETY: see the impl; the item is live.
        unsafe { obs_sceneitem_addref(item.0) }
    }

    fn release(&self, item: Item) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_group_ungroup_release(item.0) }
    }

    fn signal_refresh(&self, scene: Scene) {
        // SAFETY: see the impl; the scene is the item's parent read before
        // the ungroup, as the original keeps it.
        unsafe { obs_sceneitem_group_ungroup_refresh(scene.0) }
    }
}

/// `obs_sceneitem_group_ungroup(item)`: a NULL item does nothing. `EXPORT`
/// in `obs.h` (`rust-exports.d`).
///
/// # Safety
/// `item` is NULL or a scene item that stays alive for the call, as does the
/// scene it is in. A group that another thread can take out needs a reference
/// of the caller's own (`obs_sceneitem_addref()`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_sceneitem_group_ungroup(item: *mut c_void) {
    if let Some(item) = NonNull::new(item) {
        item_ungroup::ungroup(&Live, Item(item.as_ptr()));
    }
}

/// `obs_sceneitem_group_ungroup2(item, signal)`: a NULL item, or one with no
/// scene, does nothing. `EXPORT` in `obs.h` (`rust-exports.d`).
///
/// # Safety
/// As [`obs_sceneitem_group_ungroup`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_sceneitem_group_ungroup2(item: *mut c_void, signal: bool) {
    item_ungroup::ungroup2(
        &Live,
        NonNull::new(item).map(|item| Item(item.as_ptr())),
        signal,
    );
}
