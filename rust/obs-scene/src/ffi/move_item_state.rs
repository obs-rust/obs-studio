//! `move_active_child()` and `obs_sceneitem_move_hotkeys()` over the private
//! adapter `libobs/obs-scenes-move-item-state-fields.c.h`, which keeps the
//! items' and scenes' fields, the active-child calls, the hotkey pair calls
//! and `init_hotkeys()` in C. No layout is mirrored: the scenes, items,
//! sources and arrays stay opaque.
use crate::move_item_state::{self, MoveItemState};
use core::ffi::{c_char, c_long, c_void};

unsafe extern "C" {
    fn obs_scene_move_item_state_active_refs(item: *const c_void) -> c_long;
    fn obs_scene_move_item_state_scene_source(scene: *const c_void) -> *mut c_void;
    fn obs_scene_move_item_state_item_source(item: *const c_void) -> *mut c_void;
    fn obs_scene_move_item_state_add_active_child(parent: *mut c_void, child: *mut c_void);
    fn obs_scene_move_item_state_remove_active_child(parent: *mut c_void, child: *mut c_void);
    fn obs_scene_move_item_state_pair(item: *const c_void) -> usize;
    fn obs_scene_move_item_state_pair_save(
        pair: usize,
        data0: *mut *mut c_void,
        data1: *mut *mut c_void,
    );
    fn obs_scene_move_item_state_pair_unregister(pair: usize);
    fn obs_scene_move_item_state_source_name(source: *mut c_void) -> *const c_char;
    fn obs_scene_move_item_state_init_hotkeys(
        parent: *mut c_void,
        item: *mut c_void,
        name: *const c_char,
    );
    fn obs_scene_move_item_state_pair_load(pair: usize, data0: *mut c_void, data1: *mut c_void);
    fn obs_scene_move_item_state_array_release(array: *mut c_void);
}

/// A scene, compared by address as the original does.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Scene(*mut c_void);

/// The item that moves.
#[derive(Clone, Copy)]
struct Item(*mut c_void);

/// A source.
#[derive(Clone, Copy)]
struct Source(*mut c_void);

/// A saved binding array (may be NULL).
#[derive(Clone, Copy)]
struct Array(*mut c_void);

/// A source's name, passed through.
#[derive(Clone, Copy)]
struct Name(*const c_char);

/// The adapter.
struct Live;

fn scene(ptr: *mut c_void) -> Option<Scene> {
    (!ptr.is_null()).then_some(Scene(ptr))
}

// SAFETY (every call below): the scenes and item are the live ones the
// caller passed, as in the original; a source is the one just read from
// them, a pair the item's own and an array one the save just gave.
impl MoveItemState for Live {
    type Scene = Scene;
    type Item = Item;
    type Source = Source;
    type Pair = usize;
    type Array = Array;
    type Name = Name;

    fn active_refs(&mut self, item: Item) -> c_long {
        // SAFETY: see the impl.
        unsafe { obs_scene_move_item_state_active_refs(item.0) }
    }

    fn scene_source(&mut self, scene: Scene) -> Source {
        // SAFETY: see the impl.
        Source(unsafe { obs_scene_move_item_state_scene_source(scene.0) })
    }

    fn item_source(&mut self, item: Item) -> Source {
        // SAFETY: see the impl.
        Source(unsafe { obs_scene_move_item_state_item_source(item.0) })
    }

    fn add_active_child(&mut self, parent: Source, child: Source) {
        // SAFETY: see the impl.
        unsafe { obs_scene_move_item_state_add_active_child(parent.0, child.0) }
    }

    fn remove_active_child(&mut self, parent: Source, child: Source) {
        // SAFETY: see the impl.
        unsafe { obs_scene_move_item_state_remove_active_child(parent.0, child.0) }
    }

    fn toggle_visibility(&mut self, item: Item) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_scene_move_item_state_pair(item.0) }
    }

    fn pair_save(&mut self, pair: usize) -> (Array, Array) {
        let mut data0: *mut c_void = core::ptr::null_mut();
        let mut data1: *mut c_void = core::ptr::null_mut();
        // SAFETY: see the impl; both out pointers are live locals.
        unsafe { obs_scene_move_item_state_pair_save(pair, &mut data0, &mut data1) };
        (Array(data0), Array(data1))
    }

    fn pair_unregister(&mut self, pair: usize) {
        // SAFETY: see the impl.
        unsafe { obs_scene_move_item_state_pair_unregister(pair) }
    }

    fn source_name(&mut self, source: Source) -> Name {
        // SAFETY: see the impl.
        Name(unsafe { obs_scene_move_item_state_source_name(source.0) })
    }

    fn init_hotkeys(&mut self, parent: Scene, item: Item, name: Name) {
        // SAFETY: see the impl; the name is the source's, live for the call.
        unsafe { obs_scene_move_item_state_init_hotkeys(parent.0, item.0, name.0) }
    }

    fn pair_load(&mut self, pair: usize, data0: Array, data1: Array) {
        // SAFETY: see the impl.
        unsafe { obs_scene_move_item_state_pair_load(pair, data0.0, data1.0) }
    }

    fn array_release(&mut self, array: Array) {
        // SAFETY: see the impl; NULL is allowed.
        unsafe { obs_scene_move_item_state_array_release(array.0) }
    }
}

/// `move_active_child(from, to, item)`: hidden (`rust-hidden.d`); the static
/// `move_active_child()` of `obs-scenes-move-item-state-fields.c.h` calls it
/// for `obs_scene_reorder_items2()`, `obs_sceneitem_group_add_item()`,
/// `obs_sceneitem_group_remove_item()` and `obs_scene_insert_group()`.
///
/// # Safety
/// `from` and `to` must each be NULL or a live scene, and `item` a live
/// scene item with a source, as in the original.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_move_active_child_run(
    from: *mut c_void,
    to: *mut c_void,
    item: *mut c_void,
) {
    move_item_state::move_active_child(&mut Live, scene(from), scene(to), Item(item));
}

/// `obs_sceneitem_move_hotkeys(parent, item)`: hidden (`rust-hidden.d`); the
/// static `obs_sceneitem_move_hotkeys()` of
/// `obs-scenes-move-item-state-fields.c.h` calls it for
/// `obs_scene_reorder_items2()`.
///
/// # Safety
/// `parent` must be a live scene and `item` a live scene item with a
/// source, as in the original.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_sceneitem_move_hotkeys_run(parent: *mut c_void, item: *mut c_void) {
    move_item_state::move_hotkeys(&mut Live, Scene(parent), Item(item));
}
