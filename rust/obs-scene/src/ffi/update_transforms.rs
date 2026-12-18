//! `update_transforms_and_prune_sources()` over the private adapter
//! `libobs/obs-scenes-update-transforms-fields.c.h`, which keeps the scenes'
//! and items' fields, the video mutexes, the caller's release list,
//! `obs_source_removed()`, `obs_sceneitem_remove_internal()`,
//! `item_needs_transform_update()`, `update_item_transform()` and
//! `resize_group()` in C. No layout is mirrored: the scenes, the items and
//! the release list stay opaque.
use crate::update_transforms::{self, UpdateTransforms};
use core::ffi::c_void;

unsafe extern "C" {
    fn obs_scene_update_transforms_first_item(scene: *const c_void) -> *mut c_void;
    fn obs_scene_update_transforms_next(item: *const c_void) -> *mut c_void;
    fn obs_scene_update_transforms_group_resize_flag(group: *mut c_void) -> bool;
    fn obs_scene_update_transforms_source_removed(item: *const c_void) -> bool;
    fn obs_scene_update_transforms_remove_internal(item: *mut c_void);
    fn obs_scene_update_transforms_push_removed(remove_items: *mut c_void, item: *mut c_void);
    fn obs_scene_update_transforms_is_group(item: *const c_void) -> bool;
    fn obs_scene_update_transforms_group_scene(item: *const c_void) -> *mut c_void;
    fn obs_scene_update_transforms_video_lock(scene: *mut c_void);
    fn obs_scene_update_transforms_video_unlock(scene: *mut c_void);
    fn obs_scene_update_transforms_needs_update(
        item: *mut c_void,
        scene_size_changed: bool,
    ) -> bool;
    fn obs_scene_update_transforms_update_item(item: *mut c_void);
    fn obs_scene_update_transforms_resize_group(group: *mut c_void, scene_size_changed: bool);
}

/// A scene: the caller's, or a group item's own.
#[derive(Clone, Copy)]
struct Scene(*mut c_void);

/// An item of a scene's list, as the adapter read it.
#[derive(Clone, Copy)]
struct Item(*mut c_void);

fn non_null(ptr: *mut c_void) -> Option<Item> {
    (!ptr.is_null()).then_some(Item(ptr))
}

/// The adapter, with the caller's release list.
struct Live {
    remove_items: *mut c_void,
}

// SAFETY (every call below): the scene is the live one the caller passed
// with its video lock held, or a group item's own scene the core locked
// first; every item is one the adapter just read from that scene's list
// under its lock (or the caller's group item), passed on unchanged and in
// the original's order; the release list is the caller's.
impl UpdateTransforms for Live {
    type Scene = Scene;
    type Item = Item;

    fn first_item(&mut self, scene: Scene) -> Option<Item> {
        // SAFETY: see the impl.
        non_null(unsafe { obs_scene_update_transforms_first_item(scene.0) })
    }

    fn next(&mut self, item: Item) -> Option<Item> {
        // SAFETY: see the impl; the core reads it before any unlink.
        non_null(unsafe { obs_scene_update_transforms_next(item.0) })
    }

    fn update_group_resize(&mut self, group: Item) -> bool {
        // SAFETY: see the impl; the caller's group item.
        unsafe { obs_scene_update_transforms_group_resize_flag(group.0) }
    }

    fn source_removed(&mut self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_update_transforms_source_removed(item.0) }
    }

    fn remove_internal(&mut self, item: Item) {
        // SAFETY: see the impl; the item's next was read first.
        unsafe { obs_scene_update_transforms_remove_internal(item.0) }
    }

    fn push_removed(&mut self, item: Item) {
        // SAFETY: see the impl; the list takes over the item's reference.
        unsafe { obs_scene_update_transforms_push_removed(self.remove_items, item.0) }
    }

    fn is_group(&mut self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_update_transforms_is_group(item.0) }
    }

    fn group_scene(&mut self, item: Item) -> Scene {
        // SAFETY: see the impl; the core asked `is_group` first.
        Scene(unsafe { obs_scene_update_transforms_group_scene(item.0) })
    }

    fn video_lock(&mut self, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_scene_update_transforms_video_lock(scene.0) }
    }

    fn video_unlock(&mut self, scene: Scene) {
        // SAFETY: see the impl; the core took the lock.
        unsafe { obs_scene_update_transforms_video_unlock(scene.0) }
    }

    fn needs_transform_update(&mut self, item: Item, scene_size_changed: bool) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_update_transforms_needs_update(item.0, scene_size_changed) }
    }

    fn update_item_transform(&mut self, item: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_update_transforms_update_item(item.0) }
    }

    fn resize_group(&mut self, group: Item, scene_size_changed: bool) {
        // SAFETY: see the impl; the group's scene and its parent are
        // locked, as resize_group() assumes.
        unsafe { obs_scene_update_transforms_resize_group(group.0, scene_size_changed) }
    }
}

/// `update_transforms_and_prune_sources(scene, remove_items,
/// group_sceneitem, scene_size_changed)`: hidden (`rust-hidden.d`); the
/// static `update_transforms_and_prune_sources()` of
/// `obs-scenes-update-transforms-fields.c.h` calls it for
/// `scene_video_render()` and `obs_scene_prune_sources()`.
///
/// # Safety
/// `scene` must be a live scene whose video lock the caller holds,
/// `remove_items` the caller's live `obs_scene_item_ptr_array_t`, and
/// `group_sceneitem` NULL or the live group item whose own scene `scene` is,
/// with its parent scene locked too, as in the original.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_update_transforms_and_prune_sources(
    scene: *mut c_void,
    remove_items: *mut c_void,
    group_sceneitem: *mut c_void,
    scene_size_changed: bool,
) {
    let mut live = Live { remove_items };
    update_transforms::update_transforms(
        &mut live,
        Scene(scene),
        non_null(group_sceneitem),
        scene_size_changed,
    );
}
