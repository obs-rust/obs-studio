//! `obs_scene_enum_items` over the private adapter
//! `libobs/obs-scene-enum-items-fields.c.h`, which keeps the scene's full
//! lock, the item links, the `removed` flag, the list generation and the item
//! references in C. No layout is mirrored.
use super::group_enum::SceneCallback;
use crate::scene_enum_items::{self, Walk};
use core::ffi::c_void;
use core::ptr::NonNull;

unsafe extern "C" {
    fn obs_scene_enum_items_lock(scene: *mut c_void);
    fn obs_scene_enum_items_unlock(scene: *mut c_void);
    fn obs_scene_enum_items_first(scene: *mut c_void) -> *mut c_void;
    fn obs_scene_enum_items_next(item: *mut c_void) -> *mut c_void;
    fn obs_scene_enum_items_addref(item: *mut c_void);
    fn obs_scene_enum_items_release(item: *mut c_void);
    fn obs_scene_enum_items_removed(item: *mut c_void) -> bool;
    fn obs_scene_enum_items_generation(scene: *mut c_void) -> i64;
}

/// A non-NULL scene item.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Item(NonNull<c_void>);

/// One call's live scene, callback and param (passed through as given).
struct Libobs {
    scene: NonNull<c_void>,
    callback: SceneCallback,
    param: *mut c_void,
}

impl Walk for Libobs {
    type Item = Item;

    fn lock(&mut self) {
        // SAFETY: the caller of obs_scene_enum_items() passes a live scene.
        unsafe { obs_scene_enum_items_lock(self.scene.as_ptr()) }
    }

    fn unlock(&mut self) {
        // SAFETY: as in `lock`; this thread holds the lock it releases.
        unsafe { obs_scene_enum_items_unlock(self.scene.as_ptr()) }
    }

    fn first(&mut self) -> Option<Item> {
        // SAFETY: a live scene, read under its lock.
        NonNull::new(unsafe { obs_scene_enum_items_first(self.scene.as_ptr()) }).map(Item)
    }

    fn next(&mut self, item: Item) -> Option<Item> {
        // SAFETY: the core reads links only of items in the scene's list,
        // which the scene's lock (held) protects.
        NonNull::new(unsafe { obs_scene_enum_items_next(item.0.as_ptr()) }).map(Item)
    }

    fn addref(&mut self, item: Item) {
        // SAFETY: an item in the scene's list, under its lock.
        unsafe { obs_scene_enum_items_addref(item.0.as_ptr()) }
    }

    fn release(&mut self, item: Item) {
        // SAFETY: the snapshot's own reference, taken by `addref`, keeps the
        // item alive until this release.
        unsafe { obs_scene_enum_items_release(item.0.as_ptr()) }
    }

    fn removed(&mut self, item: Item) -> bool {
        // SAFETY: the core reads the flag only of an item in the scene's
        // list, under its lock.
        unsafe { obs_scene_enum_items_removed(item.0.as_ptr()) }
    }

    fn generation(&mut self) -> i64 {
        // SAFETY: a live scene, read under its lock.
        unsafe { obs_scene_enum_items_generation(self.scene.as_ptr()) }
    }

    fn visit(&mut self, item: Item) -> bool {
        // SAFETY: the caller's callback, with its scene and param as given
        // and an item the snapshot holds.
        unsafe { (self.callback)(self.scene.as_ptr(), item.0.as_ptr(), self.param) }
    }
}

/// `obs_scene_enum_items(scene, callback, param)`. `EXPORT` in `obs.h`
/// (`rust-exports.d`).
///
/// # Safety
/// As the original: `scene` is NULL or live, `callback` is NULL or a function
/// that takes `(scene, item, param)`; `param` is passed through unchanged.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_enum_items(
    scene: *mut c_void,
    callback: Option<SceneCallback>,
    param: *mut c_void,
) {
    let mut walk = NonNull::new(scene)
        .zip(callback)
        .map(|(scene, callback)| Libobs {
            scene,
            callback,
            param,
        });
    scene_enum_items::enum_items(walk.as_mut());
}
