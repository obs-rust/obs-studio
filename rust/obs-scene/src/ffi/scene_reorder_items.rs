//! `obs_scene_reorder_items` over the private adapter
//! `libobs/obs-scene-reorder-items-fields.c.h`, which keeps the items' and
//! the scene's fields (the list links included), the scene's reference and
//! lock and the signal in C. The order array is the caller's array of item
//! pointers, read only as pointers and handed whole to the order rule
//! (`obs_scene_item_order_match_item`); no private layout is mirrored.
use crate::ffi::scene_item_order::obs_scene_item_order_match_item;
use crate::scene_reorder_items::{self, ReorderItems};
use core::ffi::c_void;
use core::ptr::{self, NonNull};

unsafe extern "C" {
    fn obs_scene_reorder_items_get_ref(scene: *mut c_void) -> *mut c_void;
    fn obs_scene_reorder_items_release(scene: *mut c_void);
    fn obs_scene_reorder_items_lock(scene: *mut c_void);
    fn obs_scene_reorder_items_unlock(scene: *mut c_void);
    fn obs_scene_reorder_items_first(scene: *mut c_void) -> *mut c_void;
    fn obs_scene_reorder_items_next(item: *mut c_void) -> *mut c_void;
    fn obs_scene_reorder_items_set_first(scene: *mut c_void, item: *mut c_void);
    fn obs_scene_reorder_items_set_prev(item: *mut c_void, prev: *mut c_void);
    fn obs_scene_reorder_items_set_next(item: *mut c_void, next: *mut c_void);
    fn obs_scene_reorder_items_signal(item: *mut c_void);
}

/// A non-NULL scene item: the scene's, or an entry of the order.
#[derive(Clone, Copy)]
struct Item(*mut c_void);

/// A non-NULL scene: the caller's.
#[derive(Clone, Copy)]
struct Scene(*mut c_void);

/// The adapter, with the caller's array.
struct Live {
    order: *const *mut c_void,
    size: usize,
}

fn item(ptr: *mut c_void) -> Option<Item> {
    NonNull::new(ptr).map(|ptr| Item(ptr.as_ptr()))
}

fn raw(item: Option<Item>) -> *mut c_void {
    item.map_or(ptr::null_mut(), |item| item.0)
}

// SAFETY (every call below): the scene is live for the call, as the caller
// of obs_scene_reorder_items() guarantees, and referenced and locked where
// the original holds it so; every item is one the adapter or the order
// gave, passed on unchanged and in the original's order.
impl ReorderItems for Live {
    type Item = Item;
    type Scene = Scene;

    fn get_ref(&mut self, scene: Scene) -> Option<Scene> {
        // SAFETY: see the impl.
        NonNull::new(unsafe { obs_scene_reorder_items_get_ref(scene.0) })
            .map(|ptr| Scene(ptr.as_ptr()))
    }

    fn lock(&mut self, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_scene_reorder_items_lock(scene.0) }
    }

    fn first_item(&mut self, scene: Scene) -> Option<Item> {
        // SAFETY: see the impl; the scene is locked.
        item(unsafe { obs_scene_reorder_items_first(scene.0) })
    }

    fn next(&mut self, item: Item) -> Option<Item> {
        // SAFETY: see the impl; an item of the locked scene.
        self::item(unsafe { obs_scene_reorder_items_next(item.0) })
    }

    fn match_item(&mut self, item: Item, index: usize, order_matches: &mut bool) -> bool {
        // SAFETY: the caller's array and size, passed on as the original
        // passes them; `order_matches` is a local bool.
        unsafe {
            obs_scene_item_order_match_item(
                self.order.cast(),
                self.size,
                item.0,
                index,
                order_matches,
            )
        }
    }

    fn entry(&mut self, index: usize) -> Option<Item> {
        // SAFETY: the core reads only indexes below `size`, and only once
        // the check found the scene's `size` items in the array, so it is
        // non-NULL and holds `size` readable pointers.
        item(unsafe { self.order.add(index).read() })
    }

    fn set_first_item(&mut self, scene: Scene, item: Option<Item>) {
        // SAFETY: see the impl; the scene is locked.
        unsafe { obs_scene_reorder_items_set_first(scene.0, raw(item)) }
    }

    fn set_prev(&mut self, item: Item, prev: Option<Item>) {
        // SAFETY: see the impl; the scene is locked.
        unsafe { obs_scene_reorder_items_set_prev(item.0, raw(prev)) }
    }

    fn set_next(&mut self, item: Item, next: Option<Item>) {
        // SAFETY: see the impl; the scene is locked.
        unsafe { obs_scene_reorder_items_set_next(item.0, raw(next)) }
    }

    fn unlock(&mut self, scene: Scene) {
        // SAFETY: see the impl; the scene is locked.
        unsafe { obs_scene_reorder_items_unlock(scene.0) }
    }

    fn signal_reorder(&mut self, scene: Scene) {
        // SAFETY: see the impl; the scene's first item, read after the
        // unlock as the original's argument, with no lock held.
        unsafe { obs_scene_reorder_items_signal(obs_scene_reorder_items_first(scene.0)) }
    }

    fn release(&mut self, scene: Scene) {
        // SAFETY: see the impl; the reference the call took.
        unsafe { obs_scene_reorder_items_release(scene.0) }
    }
}

/// `obs_scene_reorder_items(scene, item_order, item_order_size)`: whether
/// the scene was relinked in the given order. `EXPORT` in `obs.h`
/// (`rust-exports.d`).
///
/// # Safety
/// As the original: `scene` is NULL or live; with a non-empty scene and a
/// non-zero size, `item_order` holds `item_order_size` item pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_reorder_items(
    scene: *mut c_void,
    item_order: *const *mut c_void,
    item_order_size: usize,
) -> bool {
    scene_reorder_items::reorder_items(
        &mut Live {
            order: item_order,
            size: item_order_size,
        },
        NonNull::new(scene).map(|ptr| Scene(ptr.as_ptr())),
        item_order_size,
    )
}
