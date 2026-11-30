//! `obs_sceneitem_set_info2` over the bounds getters' layout-checked item
//! prefix and the transform states' `struct obs_transform_info`. It takes
//! the existing item fields lock, stores each field where the C stores it
//! (relative position, bounds and scale through the scene's own conversions,
//! wrapped by `obs-scene-item-set-info2-fields.c.h` and
//! `obs-scene-item-bounds-setters-fields.c.h`), unlocks, then asks C to
//! update the transform, as the C does.
use super::{item_bounds_getters::SceneItemPrefix, transform_states::TransformInfo};
use crate::item_set_info2::{self, Axis, Conversion, Fields, Scalar};
use core::ffi::c_void;
use core::ptr;
use obs_graphics::ffi::vec2::vec2;

unsafe extern "C" {
    fn obs_sceneitem_fields_lock(item: *const SceneItemPrefix) -> *mut c_void;
    fn obs_sceneitem_fields_unlock(scene: *mut c_void);
    fn obs_sceneitem_pos_canvas_write(dst: *mut vec2, v: *const vec2, item: *const SceneItemPrefix);
    fn obs_sceneitem_bounds_size_from_absolute(
        dst: *mut vec2,
        v: *const vec2,
        item: *const SceneItemPrefix,
    );
    fn obs_sceneitem_scale_canvas_write(
        dst: *mut vec2,
        v: *const vec2,
        item: *const SceneItemPrefix,
    );
    fn obs_sceneitem_bounds_update_transform(item: *mut SceneItemPrefix);
}

/// A live, non-null item and info, and the parent the lock captured.
struct Item {
    item: *mut SceneItemPrefix,
    info: *const TransformInfo,
    scene: *mut c_void,
}

impl Item {
    /// The item's field and the info's field a conversion or copy pairs.
    fn fields(&self, field: Conversion) -> (*mut vec2, *const [f32; 2]) {
        let (item, info) = (self.item, self.info);
        // SAFETY: both pointers are live (see `obs_sceneitem_set_info2`);
        // only field addresses are formed, nothing is read.
        unsafe {
            match field {
                Conversion::Position => {
                    (ptr::addr_of_mut!((*item).pos), ptr::addr_of!((*info).pos))
                }
                Conversion::Bounds => (
                    ptr::addr_of_mut!((*item).bounds),
                    ptr::addr_of!((*info).bounds),
                ),
                Conversion::Scale => (
                    ptr::addr_of_mut!((*item).scale),
                    ptr::addr_of!((*info).scale),
                ),
            }
        }
    }
}

impl Fields for Item {
    fn lock(&mut self) {
        // SAFETY: a live item; C captures its parent and takes that scene's
        // video mutex.
        self.scene = unsafe { obs_sceneitem_fields_lock(self.item) };
    }
    fn absolute_coordinates(&mut self) -> bool {
        // SAFETY: a live item, under the fields lock, as the C reads it.
        unsafe { ptr::addr_of!((*self.item).absolute_coordinates).read() }
    }
    fn convert(&mut self, field: Conversion) {
        let (dst, src) = self.fields(field);
        // `struct vec2` is two floats, as `[f32; 2]` is (size 8, align 4).
        let src = src.cast::<vec2>();
        let item = self.item;
        // SAFETY: the item's field, the info's field and the live item, under
        // the fields lock, as the C passes them; C converts through the item's
        // scene size.
        unsafe {
            match field {
                Conversion::Position => obs_sceneitem_pos_canvas_write(dst, src, item),
                Conversion::Bounds => obs_sceneitem_bounds_size_from_absolute(dst, src, item),
                Conversion::Scale => obs_sceneitem_scale_canvas_write(dst, src, item),
            }
        }
    }
    fn copy(&mut self, field: Conversion) {
        let (dst, src) = self.fields(field);
        // SAFETY: the C's struct assignment: the info's two floats read, then
        // written to the item's field, under the fields lock.
        unsafe {
            let [x, y] = src.read();
            dst.write(vec2 { x, y });
        }
    }
    fn scale(&mut self, axis: Axis) -> f32 {
        let index = match axis {
            Axis::X => 0,
            Axis::Y => 1,
        };
        // SAFETY: a live info; one component, as `isfinite` reads it.
        unsafe { ptr::addr_of!((*self.info).scale).read()[index] }
    }
    fn copy_scalar(&mut self, field: Scalar) {
        let (item, info) = (self.item, self.info);
        // SAFETY: live item and info; one field read from the info, then
        // written to the item, under the fields lock.
        unsafe {
            match field {
                Scalar::Rotation => {
                    ptr::addr_of_mut!((*item).rot).write(ptr::addr_of!((*info).rot).read())
                }
                Scalar::Alignment => {
                    ptr::addr_of_mut!((*item).align).write(ptr::addr_of!((*info).alignment).read());
                }
                Scalar::BoundsAlignment => ptr::addr_of_mut!((*item).bounds_align)
                    .write(ptr::addr_of!((*info).bounds_alignment).read()),
                Scalar::CropToBounds => ptr::addr_of_mut!((*item).crop_to_bounds)
                    .write(ptr::addr_of!((*info).crop_to_bounds).read()),
            }
        }
    }
    fn bounds_type(&mut self) -> u32 {
        // SAFETY: a live info; the enum's 32 bits.
        unsafe { ptr::addr_of!((*self.info).bounds_type).read() }
    }
    fn set_bounds_type(&mut self, kind: u32) {
        // SAFETY: a live item; only this field, under the fields lock.
        unsafe { ptr::addr_of_mut!((*self.item).bounds_type).write(kind) }
    }
    fn unlock(&mut self) {
        // SAFETY: unlock exactly the captured parent, NULL for a detached item.
        unsafe { obs_sceneitem_fields_unlock(self.scene) };
    }
    fn update(&mut self) {
        // SAFETY: the live item, after the unlock, as `do_update_transform`.
        unsafe { obs_sceneitem_bounds_update_transform(self.item) };
    }
}

/// Set every field of `info` on the item: position, bounds and scale (only
/// when both scale components are finite) converted from absolute
/// coordinates unless the item uses them, then rotation, alignment, the
/// bounds type (`OBS_BOUNDS_NONE` for one outside the enum), bounds
/// alignment and crop to bounds, all under the item's fields lock; then the
/// transform update. A NULL item or info does nothing, silently.
///
/// # Safety
/// A non-null item and its parent must stay live for the call, and a
/// non-null `info` must point to a readable `struct obs_transform_info`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_sceneitem_set_info2(
    item: *mut SceneItemPrefix,
    info: *const TransformInfo,
) {
    if !item_set_info2::should_set(!item.is_null(), !info.is_null()) {
        return;
    }
    let mut fields = Item {
        item,
        info,
        scene: ptr::null_mut(),
    };
    item_set_info2::set_info2(&mut fields);
}
