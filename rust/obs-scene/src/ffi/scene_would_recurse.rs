//! `move_would_recurse()` over the private adapter
//! `libobs/obs-scenes-would-recurse-fields.c.h`, which keeps the items' and
//! scenes' `source` fields and the `obs_source_enum_full_tree()` call in C.
//! No layout is mirrored: the scenes, items and sources stay opaque.
use crate::scene_would_recurse::{self, WouldRecurse};
use core::ffi::c_void;

type EnumProc = unsafe extern "C" fn(parent: *mut c_void, child: *mut c_void, param: *mut c_void);

unsafe extern "C" {
    fn obs_scene_would_recurse_item_source(item: *const c_void) -> *mut c_void;
    fn obs_scene_would_recurse_scene_source(scene: *const c_void) -> *mut c_void;
    fn obs_scene_would_recurse_enum_full_tree(
        root: *mut c_void,
        callback: EnumProc,
        param: *mut c_void,
    );
}

/// A scene: the one the item would move into.
#[derive(Clone, Copy)]
struct Scene(*mut c_void);

/// The item that would move.
#[derive(Clone, Copy)]
struct Item(*mut c_void);

/// A source, compared by address as the original does.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Source(*mut c_void);

/// The adapter.
struct Live;

/// `contains_source_cb()`'s place: hands each child to the core's closure.
unsafe extern "C" fn child_cb(_parent: *mut c_void, child: *mut c_void, param: *mut c_void) {
    // SAFETY: `param` is the `&mut &mut dyn FnMut` that `enum_full_tree`
    // below passes, live for the whole walk, and the walk calls back on the
    // calling thread.
    let child_fn = unsafe { &mut *param.cast::<&mut dyn FnMut(Source)>() };
    child_fn(Source(child));
}

// SAFETY (every call below): the scene and item are the live ones the caller
// passed, as in the original, and the source is the item's, read just
// before.
impl WouldRecurse for Live {
    type Scene = Scene;
    type Item = Item;
    type Source = Source;

    fn item_source(&mut self, item: Item) -> Source {
        // SAFETY: see the impl.
        Source(unsafe { obs_scene_would_recurse_item_source(item.0) })
    }

    fn scene_source(&mut self, scene: Scene) -> Source {
        // SAFETY: see the impl.
        Source(unsafe { obs_scene_would_recurse_scene_source(scene.0) })
    }

    fn enum_full_tree(&mut self, root: Source, child: &mut dyn FnMut(Source)) {
        let mut child = child;
        let param: *mut &mut dyn FnMut(Source) = &mut child;
        // SAFETY: see the impl; `param` outlives the call, which runs the
        // callback only during the walk.
        unsafe { obs_scene_would_recurse_enum_full_tree(root.0, child_cb, param.cast()) }
    }
}

/// `move_would_recurse(to, item)`: hidden (`rust-hidden.d`); the static
/// `move_would_recurse()` of `obs-scenes-would-recurse-fields.c.h` calls it
/// for `obs_scene_reorder_items2()` and `obs_sceneitem_group_add_item()`.
///
/// # Safety
/// `to` must be a live scene and `item` a live scene item with a source, as
/// in the original.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_would_recurse_run(to: *mut c_void, item: *mut c_void) -> bool {
    scene_would_recurse::would_recurse(&mut Live, Scene(to), Item(item))
}
