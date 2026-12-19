//! `get_ungrouped_transform()`, `remove_group_transform()` and
//! `apply_group_transform()` over the private adapter
//! `libobs/obs-scenes-group-item-transform-fields.c.h`, which keeps the item
//! and group fields, the coordinate conversions of `obs-scene.c.h`,
//! `matrix4_inv()`, `obs_scene_group_transform()` and
//! `update_item_transform()` in C. No layout is mirrored: the items stay
//! opaque, and the vectors and matrices are `struct vec2` and
//! `struct matrix4`.
use crate::group_item_transform::{self, GroupItemTransform, Xform};
use core::ffi::c_void;
use obs_graphics::ffi::matrix4::matrix4;
use obs_graphics::ffi::vec2::vec2;
use obs_graphics::vec2::Vec2;

unsafe extern "C" {
    fn obs_scene_group_item_absolute(item: *const c_void) -> bool;
    fn obs_scene_group_item_has_parent(item: *const c_void) -> bool;
    fn obs_scene_group_item_read(
        item: *const c_void,
        pos: *mut vec2,
        scale: *mut vec2,
        rot: *mut f32,
    );
    fn obs_scene_group_item_write(
        item: *mut c_void,
        pos: *const vec2,
        scale: *const vec2,
        rot: f32,
    );
    fn obs_scene_group_item_size_to_absolute(dst: *mut vec2, v: *const vec2, item: *const c_void);
    fn obs_scene_group_item_pos_to_absolute(dst: *mut vec2, v: *const vec2, item: *const c_void);
    fn obs_scene_group_item_size_from_absolute(dst: *mut vec2, v: *const vec2, item: *const c_void);
    fn obs_scene_group_item_pos_from_absolute(dst: *mut vec2, v: *const vec2, item: *const c_void);
    fn obs_scene_group_item_draw_transform(group: *const c_void, dst: *mut matrix4);
    fn obs_scene_group_item_invert(dst: *mut matrix4, m: *const matrix4);
    fn obs_scene_group_item_rot(group: *const c_void) -> f32;
    fn obs_scene_group_item_fold(
        m: *const matrix4,
        pos: *mut vec2,
        scale: *mut vec2,
        rot: *mut f32,
        rot_delta: f32,
    );
    fn obs_scene_group_item_update(item: *mut c_void);
}

/// A scene item, or the group's item.
#[derive(Clone, Copy)]
struct Item(*mut c_void);

/// The adapter.
struct Live;

/// One of the four conversions of `obs-scene.c.h`.
type Convert = unsafe extern "C" fn(*mut vec2, *const vec2, *const c_void);

fn convert(f: Convert, v: Vec2, item: Item) -> Vec2 {
    let input = vec2::from(v);
    let mut out = vec2::default();
    // SAFETY: `out` and `input` are locals; the item is live (see the impl).
    unsafe { f(&mut out, &input, item.0) };
    Vec2::from(out)
}

// SAFETY (every call below): the items are the live item and group the
// caller passed, as in the original, and every pointer handed to the adapter
// is a local that outlives the call.
impl GroupItemTransform for Live {
    type Item = Item;
    type Matrix = matrix4;

    fn absolute_coordinates(&mut self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_group_item_absolute(item.0) }
    }

    fn has_parent(&mut self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_group_item_has_parent(item.0) }
    }

    fn item_xform(&mut self, item: Item) -> Xform {
        let mut pos = vec2::default();
        let mut scale = vec2::default();
        let mut rot = 0.0f32;
        // SAFETY: see the impl.
        unsafe { obs_scene_group_item_read(item.0, &mut pos, &mut scale, &mut rot) };
        Xform {
            pos: pos.into(),
            scale: scale.into(),
            rot,
        }
    }

    fn set_item_xform(&mut self, item: Item, x: Xform) {
        let pos = vec2::from(x.pos);
        let scale = vec2::from(x.scale);
        // SAFETY: see the impl.
        unsafe { obs_scene_group_item_write(item.0, &pos, &scale, x.rot) };
    }

    fn size_to_absolute(&mut self, v: Vec2, item: Item) -> Vec2 {
        convert(obs_scene_group_item_size_to_absolute, v, item)
    }

    fn pos_to_absolute(&mut self, v: Vec2, item: Item) -> Vec2 {
        convert(obs_scene_group_item_pos_to_absolute, v, item)
    }

    fn size_from_absolute(&mut self, v: Vec2, item: Item) -> Vec2 {
        convert(obs_scene_group_item_size_from_absolute, v, item)
    }

    fn pos_from_absolute(&mut self, v: Vec2, item: Item) -> Vec2 {
        convert(obs_scene_group_item_pos_from_absolute, v, item)
    }

    fn draw_transform(&mut self, group: Item) -> matrix4 {
        let mut m = matrix4::default();
        // SAFETY: see the impl.
        unsafe { obs_scene_group_item_draw_transform(group.0, &mut m) };
        m
    }

    fn invert(&mut self, m: matrix4) -> matrix4 {
        // matrix4_inv() leaves the destination alone for a singular matrix,
        // and the original's destination is uninitialized; zero is what a
        // fresh stack frame usually holds, and nothing reads it after a
        // failed inversion but the fold.
        let mut out = matrix4::default();
        // SAFETY: see the impl.
        unsafe { obs_scene_group_item_invert(&mut out, &m) };
        out
    }

    fn group_rot(&mut self, group: Item) -> f32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_group_item_rot(group.0) }
    }

    fn fold(&mut self, m: matrix4, x: Xform, rot_delta: f32) -> Xform {
        let mut pos = vec2::from(x.pos);
        let mut scale = vec2::from(x.scale);
        let mut rot = x.rot;
        // SAFETY: see the impl.
        unsafe { obs_scene_group_item_fold(&m, &mut pos, &mut scale, &mut rot, rot_delta) };
        Xform {
            pos: pos.into(),
            scale: scale.into(),
            rot,
        }
    }

    fn update_transform(&mut self, item: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_group_item_update(item.0) }
    }
}

/// `get_ungrouped_transform(group, item, pos, scale, rot)`: hidden
/// (`rust-hidden.d`); the static of
/// `obs-scenes-group-item-transform-fields.c.h` calls it for the scene save.
///
/// # Safety
/// `group` and `item` must be live scene items, and `pos`, `scale` and `rot`
/// readable and writable, as in the original.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_group_item_ungrouped_run(
    group: *mut c_void,
    item: *mut c_void,
    pos: *mut vec2,
    scale: *mut vec2,
    rot: *mut f32,
) {
    // SAFETY: the caller guarantees the three are readable.
    let x = unsafe {
        Xform {
            pos: (*pos).into(),
            scale: (*scale).into(),
            rot: *rot,
        }
    };
    let out = group_item_transform::ungrouped(&mut Live, Item(group), Item(item), x);
    // SAFETY: the caller guarantees the three are writable.
    unsafe {
        *pos = out.pos.into();
        *scale = out.scale.into();
        *rot = out.rot;
    }
}

/// `remove_group_transform(group, item)`: hidden (`rust-hidden.d`); the
/// static of `obs-scenes-group-item-transform-fields.c.h` calls it.
///
/// # Safety
/// `item` must be a live scene item, and `group` a live scene item or null,
/// as in the original.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_group_item_remove_run(group: *mut c_void, item: *mut c_void) {
    let group = (!group.is_null()).then_some(Item(group));
    group_item_transform::remove(&mut Live, group, Item(item));
}

/// `apply_group_transform(item, group)`: hidden (`rust-hidden.d`); the
/// static of `obs-scenes-group-item-transform-fields.c.h` calls it.
///
/// # Safety
/// `item` and `group` must be live scene items, as in the original.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_group_item_apply_run(item: *mut c_void, group: *mut c_void) {
    group_item_transform::apply(&mut Live, Item(item), Item(group));
}
