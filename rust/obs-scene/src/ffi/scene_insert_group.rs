//! `obs_scene_insert_group` over the private adapter
//! `libobs/obs-scene-insert-group-fields.c.h`, which keeps the items' and
//! scenes' fields (the list links included), `group_info`, the scenes'
//! locks, the group scene's creation, the item add, the detach, the group
//! transforms, the active-child move, the group resize, the releases and the
//! signal in C. No layout is mirrored.
use super::item_addref::obs_sceneitem_addref;
use super::item_link::store_parent;
use super::item_parent_getter::peek;
use crate::scene_insert_group::{self, GroupInsert};
use core::ffi::{c_char, c_void};
use core::ptr::{self, NonNull};

unsafe extern "C" {
    fn obs_scene_insert_group_is_group(item: *mut c_void) -> bool;
    fn obs_scene_insert_group_canvas(scene: *mut c_void) -> *mut c_void;
    fn obs_scene_insert_group_id() -> *const c_char;
    fn obs_scene_insert_group_create_id(
        canvas: *mut c_void,
        id: *const c_char,
        name: *const c_char,
    ) -> *mut c_void;
    fn obs_scene_insert_group_canvas_release(canvas: *mut c_void);
    fn obs_scene_insert_group_source(scene: *mut c_void) -> *mut c_void;
    fn obs_scene_insert_group_add_internal(
        scene: *mut c_void,
        source: *mut c_void,
        insert_after: *mut c_void,
        id: i64,
    ) -> *mut c_void;
    fn obs_scene_insert_group_release(scene: *mut c_void);
    fn obs_scene_insert_group_discard(group: *mut c_void);
    fn obs_scene_insert_group_item_release(item: *mut c_void);
    fn obs_scene_insert_group_lock(scene: *mut c_void);
    fn obs_scene_insert_group_unlock(scene: *mut c_void);
    fn obs_scene_insert_group_set_first(scene: *mut c_void, item: *mut c_void);
    fn obs_scene_insert_group_update_transform(item: *mut c_void);
    fn obs_scene_insert_group_detach(item: *mut c_void);
    fn obs_scene_insert_group_set_next(item: *mut c_void, next: *mut c_void);
    fn obs_scene_insert_group_set_prev(item: *mut c_void, prev: *mut c_void);
    fn obs_scene_item_order_position_first(scene: *const c_void) -> *mut c_void;
    fn obs_scene_insert_group_move_active_child(
        from: *mut c_void,
        to: *mut c_void,
        item: *mut c_void,
    );
    fn obs_scene_insert_group_apply_transform(item: *mut c_void, group: *mut c_void);
    fn obs_scene_insert_group_resize(group: *mut c_void, scene_resize: bool);
    fn obs_scene_insert_group_signal_add(scene: *mut c_void, item: *mut c_void);
}

/// A scene item as the caller's array or the adapter gave it; NULL only
/// where the original passes it on unchecked.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Item(*mut c_void);

/// A non-NULL scene: the caller's, or the group's new one.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Scene(*mut c_void);

/// The scene's canvas as the adapter returned it, possibly NULL.
#[derive(Clone, Copy)]
struct Canvas(*mut c_void);

/// The group's name as the caller passed it, possibly NULL.
#[derive(Clone, Copy)]
struct Name(*const c_char);

/// The adapter, with the caller's array.
struct Live {
    items: *mut *mut c_void,
}

fn raw(item: Option<Item>) -> *mut c_void {
    item.map_or(ptr::null_mut(), |item| item.0)
}

// SAFETY (every call below): the scene, the name and the array's first
// `count` items are live for the call, as the caller of
// obs_scene_insert_group() guarantees; every other scene, item and canvas is
// one the adapter just returned for them, passed on unchanged and in the
// original's order, with the same locks held.
impl GroupInsert for Live {
    type Item = Item;
    type Scene = Scene;
    type Canvas = Canvas;
    type Name = Name;

    fn item_at(&self, index: usize) -> Item {
        // SAFETY: see the impl; the core reads only indexes below `count`,
        // and only when `count` is not 0, as the original does.
        Item(unsafe { self.items.add(index).read() })
    }

    fn parent(&self, item: Item) -> Scene {
        // SAFETY: see the impl.
        Scene(unsafe { peek(item.0) })
    }

    fn is_group(&self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_insert_group_is_group(item.0) }
    }

    fn canvas(&self, scene: Scene) -> Canvas {
        // SAFETY: see the impl.
        Canvas(unsafe { obs_scene_insert_group_canvas(scene.0) })
    }

    fn create_group_scene(&self, canvas: Canvas, name: Name) -> Scene {
        // SAFETY: see the impl; group_info.id, as the original passes.
        Scene(unsafe {
            obs_scene_insert_group_create_id(canvas.0, obs_scene_insert_group_id(), name.0)
        })
    }

    fn canvas_release(&self, canvas: Canvas) {
        // SAFETY: see the impl; the reference the canvas read took.
        unsafe { obs_scene_insert_group_canvas_release(canvas.0) }
    }

    fn add_internal(
        &self,
        scene: Scene,
        group_scene: Scene,
        insert_after: Option<Item>,
    ) -> Option<Item> {
        // SAFETY: see the impl; the group scene's source, read right before
        // the add as the original's argument, and id 0, as it passes.
        let item = unsafe {
            let source = obs_scene_insert_group_source(group_scene.0);
            obs_scene_insert_group_add_internal(scene.0, source, raw(insert_after), 0)
        };
        (!item.is_null()).then_some(Item(item))
    }

    fn first_item(&self, scene: Scene) -> Option<Item> {
        // SAFETY: see the impl; the scene is locked.
        let item = unsafe { obs_scene_item_order_position_first(scene.0) };
        (!item.is_null()).then_some(Item(item))
    }

    fn discard(&self, group: Item) {
        // SAFETY: see the impl; the scene is locked and the group is in it.
        // The removed flag is the item state's (#7704), set first as the C
        // did; the adapter does the rest.
        unsafe {
            super::item_state::set_removed(group.0);
            obs_scene_insert_group_discard(group.0);
        }
    }

    fn item_release(&self, item: Item) {
        // SAFETY: see the impl; the reference the add gave, the call's to an
        // item of the array, or the scene's after a discard.
        unsafe { obs_scene_insert_group_item_release(item.0) }
    }

    fn scene_release(&self, scene: Scene) {
        // SAFETY: see the impl; the creation's reference.
        unsafe { obs_scene_insert_group_release(scene.0) }
    }

    fn lock(&self, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_scene_insert_group_lock(scene.0) }
    }

    fn unlock(&self, scene: Scene) {
        // SAFETY: see the impl; the scene is one locked.
        unsafe { obs_scene_insert_group_unlock(scene.0) }
    }

    fn set_first_item(&self, scene: Scene, item: Item) {
        // SAFETY: see the impl; both scenes are locked.
        unsafe { obs_scene_insert_group_set_first(scene.0, item.0) }
    }

    fn item_addref(&self, item: Item) {
        // SAFETY: see the impl; the scene holds the item, under its lock.
        unsafe { obs_sceneitem_addref(item.0) }
    }

    fn update_transform(&self, item: Item) {
        // SAFETY: see the impl; the call holds the item.
        unsafe { obs_scene_insert_group_update_transform(item.0) }
    }

    fn detach(&self, item: Item) {
        // SAFETY: see the impl; both scenes are locked.
        unsafe { obs_scene_insert_group_detach(item.0) }
    }

    fn set_next(&self, item: Item, next: Option<Item>) {
        // SAFETY: see the impl; both scenes are locked.
        unsafe { obs_scene_insert_group_set_next(item.0, raw(next)) }
    }

    fn set_prev(&self, item: Item, prev: Option<Item>) {
        // SAFETY: see the impl; both scenes are locked.
        unsafe { obs_scene_insert_group_set_prev(item.0, raw(prev)) }
    }

    fn set_parent(&self, item: Item, scene: Scene) {
        if let Some(item) = core::ptr::NonNull::new(item.0) {
            // SAFETY: see the impl; both scenes are locked.
            unsafe { store_parent(item, scene.0) }
        }
    }

    fn move_active_child(&self, from: Scene, to: Scene, item: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_insert_group_move_active_child(from.0, to.0, item.0) }
    }

    fn apply_group_transform(&self, item: Item, group: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_insert_group_apply_transform(item.0, group.0) }
    }

    fn resize_group(&self, group: Item) {
        // SAFETY: see the impl; both scenes are locked, as resize_group()
        // assumes; false, as the original passes.
        unsafe { obs_scene_insert_group_resize(group.0, false) }
    }

    fn signal_item_add(&self, scene: Scene, item: Item) {
        // SAFETY: see the impl; no lock is held, as in the original.
        unsafe { obs_scene_insert_group_signal_add(scene.0, item.0) }
    }
}

/// `obs_scene_insert_group(scene, name, items, count)`: the new group item,
/// or NULL. `EXPORT` in `obs.h` (`rust-exports.d`).
///
/// # Safety
/// As the original: `scene` is NULL or live; `name` is NULL or a live C
/// string; `items` holds `count` live items whenever `scene` is
/// non-NULL and `count` is not 0 (it is read without a NULL check then). An
/// item that another thread can remove needs a reference of the caller's own
/// (`obs_sceneitem_addref()`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_insert_group(
    scene: *mut c_void,
    name: *const c_char,
    items: *mut *mut c_void,
    count: usize,
) -> *mut c_void {
    raw(scene_insert_group::insert_group(
        &Live { items },
        NonNull::new(scene).map(|scene| Scene(scene.as_ptr())),
        Name(name),
        !items.is_null(),
        count,
    ))
}
