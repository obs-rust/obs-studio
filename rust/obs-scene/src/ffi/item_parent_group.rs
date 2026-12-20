//! `get_sceneitem_parent_group()` over the private adapter
//! `libobs/obs-sceneitem-parent-group-fields.c.h`, which keeps the scene's
//! and the items' fields in C. No layout is mirrored: the scene, the items
//! and the compared sub-scenes stay opaque.
use crate::item_parent_group::{self, ParentGroup};
use core::ffi::c_void;
use core::ptr::NonNull;

unsafe extern "C" {
    fn obs_sceneitem_parent_group_is_group(item: *const c_void) -> bool;
    fn obs_sceneitem_parent_group_first(scene: *const c_void) -> *mut c_void;
    fn obs_sceneitem_parent_group_next(item: *const c_void) -> *mut c_void;
    fn obs_sceneitem_parent_group_sub_scene(group: *const c_void) -> *mut c_void;
    fn obs_sceneitem_parent_group_parent(item: *const c_void) -> *mut c_void;
}

/// The adapter, over the scene being walked.
struct Live {
    scene: *mut c_void,
}

// SAFETY (every call below): the scene is the live one the caller passed,
// with its full lock held, and every item is the caller's item or one the
// adapter returned from the scene's list; a sub-scene is read only for a
// group, whose source is live.
impl ParentGroup for Live {
    type Item = NonNull<c_void>;
    type Scene = *mut c_void;

    fn is_group(&mut self, item: NonNull<c_void>) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_parent_group_is_group(item.as_ptr()) }
    }

    fn first_item(&mut self) -> Option<NonNull<c_void>> {
        // SAFETY: see the impl.
        NonNull::new(unsafe { obs_sceneitem_parent_group_first(self.scene) })
    }

    fn next(&mut self, item: NonNull<c_void>) -> Option<NonNull<c_void>> {
        // SAFETY: see the impl.
        NonNull::new(unsafe { obs_sceneitem_parent_group_next(item.as_ptr()) })
    }

    fn sub_scene(&mut self, group: NonNull<c_void>) -> *mut c_void {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_parent_group_sub_scene(group.as_ptr()) }
    }

    fn parent(&mut self, item: NonNull<c_void>) -> *mut c_void {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_parent_group_parent(item.as_ptr()) }
    }
}

/// `get_sceneitem_parent_group(scene, group_subitem)`: hidden
/// (`rust-hidden.d`); the static `get_sceneitem_parent_group()` of
/// `obs-sceneitem-parent-group-fields.c.h` calls it for
/// `obs_sceneitem_parent_group_lookup()` and `obs_scene_reorder_items2()`.
///
/// # Safety
/// `scene` must be a live `struct obs_scene` whose full lock the caller
/// holds and `group_subitem` a live `struct obs_scene_item`, as in the
/// original, which dereferences both. A NULL item returns NULL here instead
/// of crashing; no caller passes one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_sceneitem_parent_group_run(
    scene: *mut c_void,
    group_subitem: *mut c_void,
) -> *mut c_void {
    let Some(item) = NonNull::new(group_subitem) else {
        return core::ptr::null_mut();
    };
    item_parent_group::parent_group(&mut Live { scene }, item)
        .map_or(core::ptr::null_mut(), NonNull::as_ptr)
}
