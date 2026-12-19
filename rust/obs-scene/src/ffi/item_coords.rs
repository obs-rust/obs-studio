//! The scene item coordinate wrappers over the private adapter
//! `libobs/obs-scenes-item-coords-fields.c.h`, which keeps the item's group
//! and nested-scene flags, its parent's group flag, its scale and `scale_ref`
//! height and the dimension read (`get_scene_dimensions()`) in C. No layout
//! is mirrored: the item stays opaque.
//!
//! Each shim writes `dst` last, after it read the input vector, so the caller
//! may pass the same pointer for both (`pos_from_absolute(&item->pos,
//! &item->pos, item)` in `obs_scene_add_internal()`). A null pointer is not
//! checked, as in the original.
use core::ffi::c_void;
use core::ptr;

use obs_graphics::ffi::vec2::vec2;
use obs_graphics::vec2::Vec2;

use crate::item_coords::{self, ItemCoords};

unsafe extern "C" {
    fn obs_scene_item_coords_dimensions(item: *const c_void, x: *mut f32, y: *mut f32);
    fn obs_scene_item_coords_is_group(item: *const c_void) -> bool;
    fn obs_scene_item_coords_is_scene(item: *const c_void) -> bool;
    fn obs_scene_item_coords_parent_is_group(item: *const c_void) -> bool;
    fn obs_scene_item_coords_scale(item: *const c_void, dst: *mut vec2);
    fn obs_scene_item_coords_scale_ref_y(item: *const c_void) -> f32;
}

/// The scene item the caller passed.
#[derive(Clone, Copy)]
struct Item(*const c_void);

/// The adapter.
struct Live;

// SAFETY (every call below): the item is the live scene item the caller
// passed, of a started libobs, read under whatever lock the caller holds, as
// in the original.
impl ItemCoords for Live {
    type Item = Item;

    fn dimensions(&mut self, item: Item) -> (f32, f32) {
        let mut x = 0.0;
        let mut y = 0.0;
        // SAFETY: see the impl; both outputs are locals.
        unsafe { obs_scene_item_coords_dimensions(item.0, &raw mut x, &raw mut y) };
        (x, y)
    }

    fn is_group(&mut self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_coords_is_group(item.0) }
    }

    fn is_scene(&mut self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_coords_is_scene(item.0) }
    }

    fn parent_is_group(&mut self, item: Item) -> bool {
        // SAFETY: see the impl; the adapter checks the parent for NULL.
        unsafe { obs_scene_item_coords_parent_is_group(item.0) }
    }

    fn scale(&mut self, item: Item) -> Vec2 {
        let mut scale = vec2 { x: 0.0, y: 0.0 };
        // SAFETY: see the impl; the output is a local.
        unsafe { obs_scene_item_coords_scale(item.0, &raw mut scale) };
        scale.into()
    }

    fn scale_ref_y(&mut self, item: Item) -> f32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_coords_scale_ref_y(item.0) }
    }
}

/// The caller's input vector, read when the core asks for it.
///
/// # Safety
/// `v` is readable.
unsafe fn read(v: *const vec2) -> impl FnOnce() -> Vec2 {
    // SAFETY: the caller's contract.
    move || Vec2::from(unsafe { ptr::read(v) })
}

/// # Safety
/// `dst` is writable.
unsafe fn write(dst: *mut vec2, value: Vec2) {
    // SAFETY: the caller's contract.
    unsafe { ptr::write(dst, value.into()) }
}

/// `pos_from_absolute(dst, v, item)`, the static of `obs-scene.c.h`. Hidden
/// (`rust-hidden.d`), as the C is static.
///
/// # Safety
/// As the original: `item` is a live scene item of a started libobs, `v`
/// readable and `dst` writable; they may alias.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_item_coords_pos_from_absolute(
    dst: *mut vec2,
    v: *const vec2,
    item: *const c_void,
) {
    // SAFETY: the caller's contract.
    let value = item_coords::pos_from_absolute(&mut Live, Item(item), unsafe { read(v) });
    // SAFETY: the caller's contract.
    unsafe { write(dst, value) }
}

/// `pos_to_absolute(dst, v, item)`. Hidden, as the C is static.
///
/// # Safety
/// As [`obs_scene_item_coords_pos_from_absolute`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_item_coords_pos_to_absolute(
    dst: *mut vec2,
    v: *const vec2,
    item: *const c_void,
) {
    // SAFETY: the caller's contract.
    let value = item_coords::pos_to_absolute(&mut Live, Item(item), unsafe { read(v) });
    // SAFETY: the caller's contract.
    unsafe { write(dst, value) }
}

/// `size_from_absolute(dst, v, item)`. Hidden, as the C is static.
///
/// # Safety
/// As [`obs_scene_item_coords_pos_from_absolute`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_item_coords_size_from_absolute(
    dst: *mut vec2,
    v: *const vec2,
    item: *const c_void,
) {
    // SAFETY: the caller's contract.
    let value = item_coords::size_from_absolute(&mut Live, Item(item), unsafe { read(v) });
    // SAFETY: the caller's contract.
    unsafe { write(dst, value) }
}

/// `size_to_absolute(dst, v, item)`. Hidden, as the C is static.
///
/// # Safety
/// As [`obs_scene_item_coords_pos_from_absolute`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_item_coords_size_to_absolute(
    dst: *mut vec2,
    v: *const vec2,
    item: *const c_void,
) {
    // SAFETY: the caller's contract.
    let value = item_coords::size_to_absolute(&mut Live, Item(item), unsafe { read(v) });
    // SAFETY: the caller's contract.
    unsafe { write(dst, value) }
}

/// `item_canvas_scale(dst, item)`. Hidden, as the C is static.
///
/// # Safety
/// As the original: `item` is a live scene item of a started libobs and
/// `dst` writable (it may be the item's own scale).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_item_coords_canvas_scale(dst: *mut vec2, item: *const c_void) {
    let value = item_coords::item_canvas_scale(&mut Live, Item(item));
    // SAFETY: the caller's contract.
    unsafe { write(dst, value) }
}

/// `item_relative_scale(dst, v, item)`. Hidden, as the C is static.
///
/// # Safety
/// As [`obs_scene_item_coords_pos_from_absolute`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_item_coords_relative_scale(
    dst: *mut vec2,
    v: *const vec2,
    item: *const c_void,
) {
    // SAFETY: the caller's contract.
    let value = item_coords::item_relative_scale(&mut Live, Item(item), unsafe { read(v) });
    // SAFETY: the caller's contract.
    unsafe { write(dst, value) }
}
