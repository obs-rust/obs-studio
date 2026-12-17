//! `resize_scene()` and `resize_group()` over the private adapter
//! `libobs/obs-scene-resize-fields.c.h`, which keeps the items' and scenes'
//! fields, the atomics, `scene_store_size()`, `size_from_absolute()` and
//! `update_item_transform()` in C. No layout is mirrored: the item and the
//! scene stay opaque, and only `struct vec2` and `struct matrix4` (public
//! graphics types) cross by pointer.
use crate::scene_resize::{self, Resize};
use core::ffi::{c_int, c_void};
use obs_graphics::ffi::matrix4::matrix4;
use obs_graphics::ffi::vec2::vec2;
use obs_graphics::matrix4::Matrix4;
use obs_graphics::vec2::Vec2;

unsafe extern "C" {
    fn obs_scene_resize_first(scene: *const c_void) -> *mut c_void;
    fn obs_scene_resize_next(item: *const c_void) -> *mut c_void;
    fn obs_scene_resize_box_transform(item: *const c_void, transform: *mut matrix4);
    fn obs_scene_resize_store_size(scene: *mut c_void, cx: u32, cy: u32);
    fn obs_scene_resize_absolute(item: *const c_void) -> bool;
    fn obs_scene_resize_size_from_absolute(dst: *mut vec2, v: *const vec2, item: *const c_void);
    fn obs_scene_resize_get_pos(item: *const c_void, pos: *mut vec2);
    fn obs_scene_resize_set_pos(item: *mut c_void, pos: *const vec2);
    fn obs_scene_resize_update_transform(item: *mut c_void);
    fn obs_scene_resize_group_scene(group: *const c_void) -> *mut c_void;
    fn obs_scene_resize_deferred(group: *const c_void) -> i64;
    fn obs_scene_resize_bounds_type(group: *const c_void) -> c_int;
    fn obs_scene_resize_draw_transform(group: *const c_void, transform: *mut matrix4);
    fn obs_scene_resize_done(group: *mut c_void);
}

/// A scene item: one of a scene's list (never NULL), or the group as the
/// caller passed it.
#[derive(Clone, Copy)]
struct Item(*mut c_void);

fn listed(ptr: *mut c_void) -> Option<Item> {
    (!ptr.is_null()).then_some(Item(ptr))
}

/// A scene as the caller or the adapter gave it.
#[derive(Clone, Copy)]
struct Scene(*mut c_void);

/// The adapter.
struct Live;

// SAFETY (every call below): the scene, the group and every item reached
// from the scene's list are live for the call, and the scene (and for a
// group its parent) is locked by the caller, as resize_scene() and
// resize_group() assume; each item is one the adapter just returned from
// that list, passed on unchanged and in the original's order.
impl Resize for Live {
    type Item = Item;
    type Scene = Scene;

    fn first_item(&mut self, scene: Scene) -> Option<Item> {
        // SAFETY: see the impl.
        listed(unsafe { obs_scene_resize_first(scene.0) })
    }

    fn next(&mut self, item: Item) -> Option<Item> {
        // SAFETY: see the impl.
        listed(unsafe { obs_scene_resize_next(item.0) })
    }

    fn box_transform(&mut self, item: Item) -> Matrix4 {
        let mut transform = matrix4::default();
        // SAFETY: see the impl; `transform` is a local the adapter fills.
        unsafe { obs_scene_resize_box_transform(item.0, &mut transform) };
        transform.into()
    }

    fn store_size(&mut self, scene: Scene, cx: u32, cy: u32) {
        // SAFETY: see the impl.
        unsafe { obs_scene_resize_store_size(scene.0, cx, cy) }
    }

    fn absolute_coordinates(&mut self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_resize_absolute(item.0) }
    }

    fn size_from_absolute(&mut self, item: Item, v: Vec2) -> Vec2 {
        let v = vec2::from(v);
        let mut dst = vec2::default();
        // SAFETY: see the impl; both vectors are locals.
        unsafe { obs_scene_resize_size_from_absolute(&mut dst, &v, item.0) };
        dst.into()
    }

    fn pos(&mut self, item: Item) -> Vec2 {
        let mut pos = vec2::default();
        // SAFETY: see the impl; `pos` is a local the adapter fills.
        unsafe { obs_scene_resize_get_pos(item.0, &mut pos) };
        pos.into()
    }

    fn set_pos(&mut self, item: Item, pos: Vec2) {
        let pos = vec2::from(pos);
        // SAFETY: see the impl; `pos` is a local.
        unsafe { obs_scene_resize_set_pos(item.0, &pos) }
    }

    fn update_transform(&mut self, item: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_resize_update_transform(item.0) }
    }

    fn group_scene(&mut self, group: Item) -> Scene {
        // SAFETY: see the impl; a group item's source is its scene's.
        Scene(unsafe { obs_scene_resize_group_scene(group.0) })
    }

    fn defer_count(&mut self, group: Item) -> i64 {
        // SAFETY: see the impl.
        unsafe { obs_scene_resize_deferred(group.0) }
    }

    fn bounds_type(&mut self, group: Item) -> i32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_resize_bounds_type(group.0) }
    }

    fn draw_transform(&mut self, group: Item) -> Matrix4 {
        let mut transform = matrix4::default();
        // SAFETY: see the impl; `transform` is a local the adapter fills.
        unsafe { obs_scene_resize_draw_transform(group.0, &mut transform) };
        transform.into()
    }

    fn clear_group_resize(&mut self, group: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_resize_done(group.0) }
    }
}

/// `resize_scene(scene)`: hidden (`rust-hidden.d`); the static
/// `resize_scene()` of `obs-scene-resize-fields.c.h` calls it.
///
/// # Safety
/// As the original: `scene` is live and locked, and so is every item of
/// its list.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_resize(scene: *mut c_void) {
    scene_resize::resize_scene(&mut Live, Scene(scene));
}

/// `resize_group(group, scene_resize)`: hidden (`rust-hidden.d`); the
/// static `resize_group()` of `obs-scene-resize-fields.c.h` calls it.
///
/// # Safety
/// As the original: `group` is a live group item whose scene and parent
/// scene are locked, and every item of its scene's list is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_resize_group(group: *mut c_void, scene_resize: bool) {
    scene_resize::resize_group(&mut Live, Item(group), scene_resize);
}
