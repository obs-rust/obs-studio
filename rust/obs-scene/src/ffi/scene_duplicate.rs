//! `obs_scene_duplicate` over the private adapter
//! `libobs/obs-scene-duplicate-fields.c.h`, which keeps the items' and
//! scenes' fields (the list links included), the lock, the canvas, the scene
//! creation, the filter and private-settings copies, the source lookups,
//! copies, references and releases, `obs_scene_add()`,
//! `duplicate_item_data()` and `resize_scene()` in C. No layout is mirrored.
use super::item_parent_getter::peek;
use crate::scene_duplicate::{self, Duplicate};
use core::ffi::{c_char, c_int, c_void};
use core::ptr::{self, NonNull};

unsafe extern "C" {
    fn obs_scene_duplicate_null();
    fn obs_scene_duplicate_lock(scene: *mut c_void);
    fn obs_scene_duplicate_unlock(scene: *mut c_void);
    fn obs_scene_duplicate_first(scene: *mut c_void) -> *mut c_void;
    fn obs_scene_duplicate_next(item: *mut c_void) -> *mut c_void;
    fn obs_scene_duplicate_item_addref(item: *mut c_void);
    fn obs_scene_duplicate_item_release(item: *mut c_void);
    fn obs_scene_duplicate_canvas(scene: *mut c_void) -> *mut c_void;
    fn obs_scene_duplicate_id(scene: *mut c_void) -> *const c_char;
    fn obs_scene_duplicate_create_id(
        canvas: *mut c_void,
        id: *const c_char,
        name: *const c_char,
    ) -> *mut c_void;
    fn obs_scene_duplicate_create_private_id(
        canvas: *mut c_void,
        id: *const c_char,
        name: *const c_char,
    ) -> *mut c_void;
    fn obs_scene_duplicate_canvas_release(canvas: *mut c_void);
    fn obs_scene_duplicate_copy_fields(new_scene: *mut c_void, scene: *mut c_void);
    fn obs_scene_duplicate_copy_filters(new_scene: *mut c_void, scene: *mut c_void);
    fn obs_scene_duplicate_copy_private_settings(new_scene: *mut c_void, scene: *mut c_void);
    fn obs_scene_duplicate_is_group(scene: *mut c_void) -> bool;
    fn obs_scene_duplicate_item_is_group(item: *mut c_void) -> bool;
    fn obs_scene_duplicate_item_source(item: *mut c_void) -> *mut c_void;
    fn obs_scene_duplicate_group_scene(source: *mut c_void) -> *mut c_void;
    fn obs_scene_duplicate_scene_source(scene: *mut c_void) -> *mut c_void;
    fn obs_scene_duplicate_source_name(source: *mut c_void) -> *const c_char;
    fn obs_scene_duplicate_get_ref(source: *mut c_void) -> *mut c_void;
    fn obs_scene_duplicate_source(
        source: *mut c_void,
        name: *const c_char,
        create_private: bool,
    ) -> *mut c_void;
    fn obs_scene_duplicate_add(scene: *mut c_void, source: *mut c_void) -> *mut c_void;
    fn obs_scene_duplicate_item_data(
        dst: *mut c_void,
        src: *mut c_void,
        defer_texture_update: bool,
        duplicate_hotkeys: bool,
    );
    fn obs_scene_duplicate_release(source: *mut c_void);
    fn obs_scene_duplicate_resize(scene: *mut c_void);
}

/// A scene: the caller's, a group's, or one the adapter created.
#[derive(Clone, Copy)]
struct Scene(*mut c_void);

/// A scene item of the old scene, or a new one that the adapter added.
#[derive(Clone, Copy)]
struct Item(*mut c_void);

/// A source: an item's, or one a lookup, reference or copy returned.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Source(*mut c_void);

/// A name as `obs_source_get_name()` gives it, or the caller's.
#[derive(Clone, Copy)]
struct Name(*const c_char);

fn non_null(ptr: *mut c_void) -> Option<*mut c_void> {
    NonNull::new(ptr).map(NonNull::as_ptr)
}

/// The adapter.
struct Live;

// SAFETY (every call below): the scenes, items and sources are the caller's
// live scene, the items its list held under the lock (each with the
// snapshot's reference until the end), and the scenes, items and sources the
// adapter returned non-NULL, which the call holds references to; each call
// is one the original makes, with the same arguments.
impl Duplicate for Live {
    type Scene = Scene;
    type Item = Item;
    type Source = Source;
    type Name = Name;

    fn null_scene(&mut self) {
        // SAFETY: only logs.
        unsafe { obs_scene_duplicate_null() }
    }

    fn lock(&mut self, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_scene_duplicate_lock(scene.0) }
    }

    fn unlock(&mut self, scene: Scene) {
        // SAFETY: see the impl; the scene is the one locked.
        unsafe { obs_scene_duplicate_unlock(scene.0) }
    }

    fn first(&mut self, scene: Scene) -> Option<Item> {
        // SAFETY: see the impl; under the scene's lock, or on the new scene
        // as the original's get_child_at_idx() reads it.
        non_null(unsafe { obs_scene_duplicate_first(scene.0) }).map(Item)
    }

    fn next(&mut self, item: Item) -> Option<Item> {
        // SAFETY: see the impl.
        non_null(unsafe { obs_scene_duplicate_next(item.0) }).map(Item)
    }

    fn item_addref(&mut self, item: Item) {
        // SAFETY: see the impl; under the scene's lock.
        unsafe { obs_scene_duplicate_item_addref(item.0) }
    }

    fn item_release(&mut self, item: Item) {
        // SAFETY: see the impl; the snapshot's reference, or the one that came
        // with a new item.
        unsafe { obs_scene_duplicate_item_release(item.0) }
    }

    fn create(&mut self, scene: Scene, name: Name, private: bool) -> Scene {
        // SAFETY: see the impl; the canvas reference is released after the
        // create, as in the original, and the name is the caller's or a
        // live source's.
        unsafe {
            let canvas = obs_scene_duplicate_canvas(scene.0);
            let id = obs_scene_duplicate_id(scene.0);
            let new_scene = if private {
                obs_scene_duplicate_create_private_id(canvas, id, name.0)
            } else {
                obs_scene_duplicate_create_id(canvas, id, name.0)
            };
            obs_scene_duplicate_canvas_release(canvas);
            Scene(new_scene)
        }
    }

    fn copy_fields(&mut self, new_scene: Scene, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_scene_duplicate_copy_fields(new_scene.0, scene.0) }
    }

    fn copy_filters(&mut self, new_scene: Scene, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_scene_duplicate_copy_filters(new_scene.0, scene.0) }
    }

    fn copy_private_settings(&mut self, new_scene: Scene, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_scene_duplicate_copy_private_settings(new_scene.0, scene.0) }
    }

    fn is_group(&mut self, scene: Scene) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_duplicate_is_group(scene.0) }
    }

    fn item_is_group(&mut self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_duplicate_item_is_group(item.0) }
    }

    fn item_source(&mut self, item: Item) -> Source {
        // SAFETY: see the impl.
        Source(unsafe { obs_scene_duplicate_item_source(item.0) })
    }

    fn group_scene(&mut self, source: Source) -> Option<Scene> {
        // SAFETY: see the impl; obs_group_from_source() takes NULL too.
        non_null(unsafe { obs_scene_duplicate_group_scene(source.0) }).map(Scene)
    }

    fn scene_source(&mut self, scene: Scene) -> Option<Source> {
        // SAFETY: see the impl.
        non_null(unsafe { obs_scene_duplicate_scene_source(scene.0) }).map(Source)
    }

    fn source_name(&mut self, source: Source) -> Name {
        // SAFETY: see the impl.
        Name(unsafe { obs_scene_duplicate_source_name(source.0) })
    }

    fn get_ref(&mut self, source: Source) -> Option<Source> {
        // SAFETY: see the impl; obs_source_get_ref() takes NULL too.
        non_null(unsafe { obs_scene_duplicate_get_ref(source.0) }).map(Source)
    }

    fn duplicate_source(
        &mut self,
        source: Source,
        name: Option<Name>,
        private: bool,
    ) -> Option<Source> {
        let name = name.map_or(ptr::null(), |name| name.0);
        // SAFETY: see the impl; obs_source_duplicate() checks the source for
        // NULL, and a NULL name asks for a new one.
        non_null(unsafe { obs_scene_duplicate_source(source.0, name, private) }).map(Source)
    }

    fn add(&mut self, scene: Scene, source: Source) -> Option<Item> {
        // SAFETY: see the impl; the call holds a reference to the source.
        non_null(unsafe { obs_scene_duplicate_add(scene.0, source.0) }).map(Item)
    }

    fn in_scene(&mut self, item: Item, scene: Scene) -> bool {
        // SAFETY: see the impl; the call holds a reference to the item.
        unsafe { peek(item.0) == scene.0 }
    }

    fn copy_item_data(&mut self, new_item: Item, item: Item) {
        // SAFETY: see the impl; the new item is in the new scene.
        unsafe { obs_scene_duplicate_item_data(new_item.0, item.0, false, false) }
    }

    fn release_source(&mut self, source: Option<Source>) {
        let source = source.map_or(ptr::null_mut(), |source| source.0);
        // SAFETY: see the impl; a reference the call took, or NULL, which
        // obs_source_release() ignores.
        unsafe { obs_scene_duplicate_release(source) }
    }

    fn resize(&mut self, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_scene_duplicate_resize(scene.0) }
    }
}

/// `obs_scene_duplicate(scene, name, type)`: the new scene, or NULL for a
/// NULL scene. `EXPORT` in `obs.h` (`rust-exports.d`).
///
/// # Safety
/// As the original: `scene` is NULL or live; `name` is NULL or a string;
/// `dup_type` is an `enum obs_scene_duplicate_type` value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_duplicate(
    scene: *mut c_void,
    name: *const c_char,
    dup_type: c_int,
) -> *mut c_void {
    scene_duplicate::duplicate(&mut Live, non_null(scene).map(Scene), Name(name), dup_type)
        .map_or(ptr::null_mut(), |scene| scene.0)
}
