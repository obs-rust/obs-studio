//! `obs_scene_add_group`, `obs_scene_add_group2` and `obs_scene_insert_group2`
//! over the private adapter `libobs/obs-scene-add-group-fields.c.h`, which
//! keeps `obs_scene_insert_group()` and the static `signal_refresh()` in C.
//! No layout is mirrored.
use crate::scene_add_group::{self, InsertGroup};
use core::ffi::{c_char, c_void};
use core::ptr::{self, NonNull};

unsafe extern "C" {
    fn obs_scene_add_group_insert(
        scene: *mut c_void,
        name: *const c_char,
        items: *mut *mut c_void,
        count: usize,
    ) -> *mut c_void;
    fn obs_scene_add_group_refresh(scene: *mut c_void);
}

/// A new, non-NULL group item.
#[derive(Clone, Copy)]
struct Item(NonNull<c_void>);

/// The caller's `items` and `count`, as passed (NULL included).
#[derive(Clone, Copy)]
struct Items {
    items: *mut *mut c_void,
    count: usize,
}

/// The scene and name as the caller passed them, NULL included.
struct Request {
    scene: *mut c_void,
    name: *const c_char,
}

impl InsertGroup for Request {
    type Item = Item;
    type Items = Items;

    fn insert_group(&self, items: Option<Items>) -> Option<Item> {
        let Items { items, count } = items.unwrap_or(Items {
            items: ptr::null_mut(),
            count: 0,
        });
        // SAFETY: every argument is passed on unchanged (NULL, 0 for no
        // items), as the original does; obs_scene_insert_group() checks the
        // scene for NULL and otherwise takes the scene, the name and `count`
        // items as live, as the caller of the entry guarantees.
        let item = unsafe { obs_scene_add_group_insert(self.scene, self.name, items, count) };
        NonNull::new(item).map(Item)
    }

    fn signal_refresh(&self) {
        // SAFETY: obs_scene_insert_group() returned an item, so the scene is
        // non-NULL and live.
        unsafe { obs_scene_add_group_refresh(self.scene) }
    }
}

fn into_ptr(item: Option<Item>) -> *mut c_void {
    item.map_or(ptr::null_mut(), |item| item.0.as_ptr())
}

/// `obs_scene_add_group(scene, name)`: the new group item, or NULL.
/// `EXPORT` in `obs.h` (`rust-exports.d`).
///
/// # Safety
/// As the original: `scene` is NULL or live; `name` is NULL or a live C
/// string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_add_group(
    scene: *mut c_void,
    name: *const c_char,
) -> *mut c_void {
    into_ptr(scene_add_group::add_group(&Request { scene, name }))
}

/// `obs_scene_add_group2(scene, name, signal)`: the new group item, or NULL.
/// `EXPORT` in `obs.h` (`rust-exports.d`).
///
/// # Safety
/// As [`obs_scene_add_group`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_add_group2(
    scene: *mut c_void,
    name: *const c_char,
    signal: bool,
) -> *mut c_void {
    into_ptr(scene_add_group::add_group2(
        &Request { scene, name },
        signal,
    ))
}

/// `obs_scene_insert_group2(scene, name, items, count, signal)`: the new
/// group item, or NULL. `EXPORT` in `obs.h` (`rust-exports.d`).
///
/// # Safety
/// As the original: as [`obs_scene_add_group`], and `items` holds `count`
/// live items whenever `scene` is non-NULL and `count` is not 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_insert_group2(
    scene: *mut c_void,
    name: *const c_char,
    items: *mut *mut c_void,
    count: usize,
    signal: bool,
) -> *mut c_void {
    into_ptr(scene_add_group::insert_group2(
        &Request { scene, name },
        Some(Items { items, count }),
        signal,
    ))
}
