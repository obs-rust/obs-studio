//! `obs_scene_reorder_items2` over the private adapter
//! `libobs/obs-scene-reorder-items2-fields.c.h`, which keeps the items' and
//! scenes' fields (the list links included), the scenes' references and
//! locks, the recursion check and its warning, the order check, the
//! parent-group lookup, the group transforms, the hotkey moves, the
//! active-child moves, the group resize and the signal in C. The order array
//! is `struct obs_sceneitem_order_info` of `obs.h`, read as [`OrderInfo`];
//! no private layout is mirrored.
use super::item_link::store_parent;
use crate::ffi::scene_item_order::{
    OBS_SCENE_ITEM_ORDER_APPLY, OrderInfo, obs_scene_item_order_in_group_run,
};
use crate::scene_reorder_items2::{self, Reorder};
use core::ffi::{c_int, c_void};
use core::ptr::{self, NonNull};

unsafe extern "C" {
    fn obs_scene_reorder_items2_is_group(item: *mut c_void) -> bool;
    fn obs_scene_reorder_items2_group_scene(group: *mut c_void) -> *mut c_void;
    fn obs_scene_reorder_items2_parent(item: *mut c_void) -> *mut c_void;
    fn obs_scene_reorder_items2_would_recurse(to: *mut c_void, item: *mut c_void) -> bool;
    fn obs_scene_reorder_items2_warn_recursion(item: *mut c_void, group: *mut c_void);
    fn obs_scene_reorder_items2_get_ref(scene: *mut c_void) -> *mut c_void;
    fn obs_scene_reorder_items2_addref(scene: *mut c_void);
    fn obs_scene_reorder_items2_release(scene: *mut c_void);
    fn obs_scene_reorder_items2_lock(scene: *mut c_void);
    fn obs_scene_reorder_items2_unlock(scene: *mut c_void);
    fn obs_scene_reorder_items2_check(
        scene: *mut c_void,
        items: *mut OrderInfo,
        size: usize,
    ) -> c_int;
    fn obs_scene_reorder_items2_parent_group(scene: *mut c_void, item: *mut c_void) -> *mut c_void;
    fn obs_scene_reorder_items2_remove_transform(group: *mut c_void, item: *mut c_void);
    fn obs_scene_reorder_items2_first(scene: *mut c_void) -> *mut c_void;
    fn obs_scene_reorder_items2_set_first(scene: *mut c_void, item: *mut c_void);
    fn obs_scene_reorder_items2_move_hotkeys(parent: *mut c_void, item: *mut c_void);
    fn obs_scene_reorder_items2_scene_is_group(scene: *mut c_void) -> bool;
    fn obs_scene_reorder_items2_set_prev(item: *mut c_void, prev: *mut c_void);
    fn obs_scene_reorder_items2_set_next(item: *mut c_void, next: *mut c_void);
    fn obs_scene_reorder_items2_move_active_child(
        from: *mut c_void,
        to: *mut c_void,
        item: *mut c_void,
    );
    fn obs_scene_reorder_items2_apply_transform(item: *mut c_void, group: *mut c_void);
    fn obs_scene_reorder_items2_resize(group: *mut c_void, scene_resize: bool);
    fn obs_scene_reorder_items2_signal(item: *mut c_void);
}

/// A non-NULL scene item: an entry's, or one the adapter returned.
#[derive(Clone, Copy)]
struct Item(*mut c_void);

/// A non-NULL scene: the caller's, a group's, or an item's parent.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Scene(*mut c_void);

/// The adapter, with the caller's array.
struct Live {
    order: *mut OrderInfo,
    size: usize,
}

fn item(ptr: *const c_void) -> Option<Item> {
    NonNull::new(ptr.cast_mut()).map(|ptr| Item(ptr.as_ptr()))
}

fn scene(ptr: *mut c_void) -> Option<Scene> {
    NonNull::new(ptr).map(|ptr| Scene(ptr.as_ptr()))
}

fn raw_item(item: Option<Item>) -> *mut c_void {
    item.map_or(ptr::null_mut(), |item| item.0)
}

fn raw_scene(scene: Option<Scene>) -> *mut c_void {
    scene.map_or(ptr::null_mut(), |scene| scene.0)
}

impl Live {
    fn entry(&self, index: usize) -> OrderInfo {
        // SAFETY: the core reads only indexes below `size`, and only when
        // the array is non-NULL and `size` is not 0, as the original does;
        // the caller guarantees `size` readable entries.
        unsafe { self.order.add(index).read() }
    }
}

// SAFETY (every call below): the scene and the order's items are live for
// the call, as the caller of obs_scene_reorder_items2() guarantees; every
// other scene and item is one the adapter or the order just gave, passed on
// unchanged and in the original's order, with the same locks held.
impl Reorder for Live {
    type Item = Item;
    type Scene = Scene;

    fn entry_group(&self, index: usize) -> Option<Item> {
        item(self.entry(index).group)
    }

    fn entry_item(&self, index: usize) -> Option<Item> {
        item(self.entry(index).item)
    }

    fn is_group(&self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_reorder_items2_is_group(item.0) }
    }

    fn group_scene(&self, group: Item) -> Scene {
        // SAFETY: see the impl; a group item's source data is its scene,
        // passed on unchecked as the original does.
        Scene(unsafe { obs_scene_reorder_items2_group_scene(group.0) })
    }

    fn parent(&self, item: Item) -> Option<Scene> {
        // SAFETY: see the impl.
        scene(unsafe { obs_scene_reorder_items2_parent(item.0) })
    }

    fn would_recurse(&self, to: Scene, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_reorder_items2_would_recurse(to.0, item.0) }
    }

    fn warn_recursion(&self, item: Item, group: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_reorder_items2_warn_recursion(item.0, group.0) }
    }

    fn get_ref(&self, scene: Scene) -> Option<Scene> {
        // SAFETY: see the impl.
        self::scene(unsafe { obs_scene_reorder_items2_get_ref(scene.0) })
    }

    fn addref(&self, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_scene_reorder_items2_addref(scene.0) }
    }

    fn release(&self, scene: Scene) {
        // SAFETY: see the impl; a reference the call took.
        unsafe { obs_scene_reorder_items2_release(scene.0) }
    }

    fn lock(&self, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_scene_reorder_items2_lock(scene.0) }
    }

    fn unlock(&self, scene: Scene) {
        // SAFETY: see the impl; the scene is one locked.
        unsafe { obs_scene_reorder_items2_unlock(scene.0) }
    }

    fn order_applies(&self, scene: Scene) -> bool {
        // SAFETY: see the impl; the caller's array and size, under the
        // scene's lock.
        let check = unsafe { obs_scene_reorder_items2_check(scene.0, self.order, self.size) };
        check == OBS_SCENE_ITEM_ORDER_APPLY
    }

    fn parent_group(&self, scene: Scene, item: Item) -> Option<Item> {
        // SAFETY: see the impl; the scene is locked.
        self::item(unsafe { obs_scene_reorder_items2_parent_group(scene.0, item.0) })
    }

    fn remove_group_transform(&self, group: Option<Item>, item: Item) {
        // SAFETY: see the impl; a NULL group is passed on, as in C.
        unsafe { obs_scene_reorder_items2_remove_transform(raw_item(group), item.0) }
    }

    fn first_item(&self, scene: Scene) -> Option<Item> {
        // SAFETY: see the impl; the scene's lock is held.
        item(unsafe { obs_scene_reorder_items2_first(scene.0) })
    }

    fn set_first_item(&self, scene: Scene, item: Option<Item>) {
        // SAFETY: see the impl; the scene's lock is held.
        unsafe { obs_scene_reorder_items2_set_first(scene.0, raw_item(item)) }
    }

    fn in_group_run(&self, head: usize, index: usize) -> bool {
        // SAFETY: the caller's array of `size` readable entries.
        unsafe { obs_scene_item_order_in_group_run(self.order, self.size, head, index) }
    }

    fn move_hotkeys(&self, parent: Scene, item: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_reorder_items2_move_hotkeys(parent.0, item.0) }
    }

    fn scene_is_group(&self, scene: Scene) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_reorder_items2_scene_is_group(scene.0) }
    }

    fn set_prev(&self, item: Item, prev: Option<Item>) {
        // SAFETY: see the impl; the scenes are locked.
        unsafe { obs_scene_reorder_items2_set_prev(item.0, raw_item(prev)) }
    }

    fn set_next(&self, item: Item, next: Option<Item>) {
        // SAFETY: see the impl; the scenes are locked.
        unsafe { obs_scene_reorder_items2_set_next(item.0, raw_item(next)) }
    }

    fn set_parent(&self, item: Item, scene: Scene) {
        if let Some(item) = core::ptr::NonNull::new(item.0) {
            // SAFETY: see the impl; both scenes are locked.
            unsafe { store_parent(item, scene.0) }
        }
    }

    fn move_active_child(&self, from: Option<Scene>, to: Scene, item: Item) {
        // SAFETY: see the impl; a NULL parent is passed on, as in C.
        unsafe { obs_scene_reorder_items2_move_active_child(raw_scene(from), to.0, item.0) }
    }

    fn apply_group_transform(&self, item: Item, group: Option<Item>) {
        // SAFETY: see the impl; the entry's group, as the original passes.
        unsafe { obs_scene_reorder_items2_apply_transform(item.0, raw_item(group)) }
    }

    fn resize_group(&self, group: Item) {
        // SAFETY: see the impl; the group's scene is locked, as
        // resize_group() assumes; false, as the original passes.
        unsafe { obs_scene_reorder_items2_resize(group.0, false) }
    }

    fn signal_reorder(&self, scene: Scene) {
        // SAFETY: see the impl; the scene's first item, read after the
        // unlock as the original's argument, with no lock held.
        unsafe { obs_scene_reorder_items2_signal(obs_scene_reorder_items2_first(scene.0)) }
    }
}

/// `obs_scene_reorder_items2(scene, item_order, item_order_size)`: whether
/// the scene was relinked in the given order. `EXPORT` in `obs.h`
/// (`rust-exports.d`).
///
/// # Safety
/// As the original: `scene` is NULL or live; `item_order` is NULL or holds
/// `item_order_size` entries whose groups and items are NULL or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_reorder_items2(
    scene: *mut c_void,
    item_order: *mut OrderInfo,
    item_order_size: usize,
) -> bool {
    scene_reorder_items2::reorder_items2(
        &Live {
            order: item_order,
            size: item_order_size,
        },
        self::scene(scene),
        !item_order.is_null(),
        item_order_size,
    )
}
