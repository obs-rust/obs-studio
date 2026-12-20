//! `sceneitems_check2()` over the private adapter
//! `libobs/obs-scenes-reorder-check-fields.c.h`, which keeps the scenes'
//! and items' fields and the full locks in C. No layout is mirrored: the
//! scenes and items stay opaque, and the pairs cross as
//! `struct obs_sceneitem_order_info` ([`OrderInfo`]).
use crate::ffi::scene_item_order::{OrderInfo, check_value};
use crate::item_order::reorder_check_pairs;
use crate::scene_reorder_check::{self, CurrentOrder};
use core::ffi::{c_int, c_void};

unsafe extern "C" {
    fn obs_scene_reorder_check_first_item(scene: *const c_void) -> *mut c_void;
    fn obs_scene_reorder_check_next(item: *const c_void) -> *mut c_void;
    fn obs_scene_reorder_check_is_group(item: *const c_void) -> bool;
    fn obs_scene_reorder_check_group_scene(item: *const c_void) -> *mut c_void;
    fn obs_scene_reorder_check_full_lock(scene: *mut c_void);
    fn obs_scene_reorder_check_full_unlock(scene: *mut c_void);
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

/// The adapter.
struct Live;

// SAFETY (every call below): the scene is the live one the caller passed
// with its full lock held, or a group item's own scene, which the core locks
// before reading its list; every item is one the adapter just read from
// that scene's list under its lock, passed on unchanged and in the
// original's order.
impl CurrentOrder for Live {
    type Scene = Scene;
    type Item = Item;

    fn first_item(&mut self, scene: Scene) -> Option<Item> {
        // SAFETY: see the impl.
        non_null(unsafe { obs_scene_reorder_check_first_item(scene.0) })
    }

    fn next(&mut self, item: Item) -> Option<Item> {
        // SAFETY: see the impl.
        non_null(unsafe { obs_scene_reorder_check_next(item.0) })
    }

    fn is_group(&mut self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_reorder_check_is_group(item.0) }
    }

    fn group_scene(&mut self, item: Item) -> Scene {
        // SAFETY: see the impl; the core asked `is_group` first.
        Scene(unsafe { obs_scene_reorder_check_group_scene(item.0) })
    }

    fn full_lock(&mut self, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_scene_reorder_check_full_lock(scene.0) }
    }

    fn full_unlock(&mut self, scene: Scene) {
        // SAFETY: see the impl; the core took the lock.
        unsafe { obs_scene_reorder_check_full_unlock(scene.0) }
    }
}

/// `sceneitems_check2(scene, items, size)`: hidden (`rust-hidden.d`); the
/// static `sceneitems_check2()` of `obs-scenes-reorder-check-fields.c.h`
/// calls it for `obs_scene_reorder_items2_check()`. Returns an
/// `enum obs_scene_item_order_check` value.
///
/// # Safety
/// `scene` must be a live scene whose full lock the caller holds, and with
/// `size` above 0, `items` must point to `size` readable pairs, as in the
/// original.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_reorder_check_run(
    scene: *mut c_void,
    items: *const OrderInfo,
    size: usize,
) -> c_int {
    let current: Vec<OrderInfo> = scene_reorder_check::current_order(&mut Live, Scene(scene))
        .into_iter()
        .map(|entry| OrderInfo {
            group: entry.group.map_or(core::ptr::null(), |g| g.0.cast_const()),
            item: entry.item.0.cast_const(),
        })
        .collect();
    let order = if size == 0 || items.is_null() {
        &[][..]
    } else {
        // SAFETY: the caller guarantees `size` readable pairs at `items`.
        unsafe { core::slice::from_raw_parts(items, size) }
    };
    check_value(reorder_check_pairs(&current, order))
}
