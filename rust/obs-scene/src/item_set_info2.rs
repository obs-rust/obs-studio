//! `obs_sceneitem_set_info2` of `obs-scene-item-set-info2.c.h`, with its
//! helper `scene_item_set_info_internal`: every field of a
//! `struct obs_transform_info` stored into a scene item under the item's
//! fields lock, then the transform update after the unlock.
//!
//! The safe core decides the order and the checks; the item and the caller's
//! info stay behind [`Fields`], so each field is read where the C reads it.

use crate::item_bounds_setters::valid_bounds_type;
pub use crate::item_info_getters::Conversion;

/// A plain field copied from the info to the item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scalar {
    /// `item->rot = info->rot`.
    Rotation,
    /// `item->align = info->alignment`.
    Alignment,
    /// `item->bounds_align = info->bounds_alignment`.
    BoundsAlignment,
    /// `item->crop_to_bounds = info->crop_to_bounds`.
    CropToBounds,
}

/// A scale component, read for the finite check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
}

/// The item and the caller's info, as the setter reaches them.
pub trait Fields {
    /// `item_fields_lock`: the parent's video lock, if it has a parent.
    fn lock(&mut self);
    /// The item's `absolute_coordinates`, read under the lock.
    fn absolute_coordinates(&mut self) -> bool;
    /// Relative coordinates: the info's position, bounds or scale through the
    /// scene's conversion (`pos_from_absolute`, `size_from_absolute`,
    /// `item_relative_scale`) into the item's field.
    fn convert(&mut self, field: Conversion);
    /// Absolute coordinates: the info's position, bounds or scale stored as
    /// it is.
    fn copy(&mut self, field: Conversion);
    /// One component of the info's scale.
    fn scale(&mut self, axis: Axis) -> f32;
    /// A plain field, copied.
    fn copy_scalar(&mut self, field: Scalar);
    /// The info's bounds type, as the enum's 32 bits.
    fn bounds_type(&mut self) -> u32;
    /// Store the checked bounds type.
    fn set_bounds_type(&mut self, kind: u32);
    /// `item_fields_unlock`.
    fn unlock(&mut self);
    /// `do_update_transform`, after the unlock.
    fn update(&mut self);
}

/// The null check of `obs_sceneitem_set_info2`: a NULL item or a NULL info
/// does nothing, and nothing is logged.
#[must_use]
pub fn should_set(item: bool, info: bool) -> bool {
    item && info
}

/// `obs_sceneitem_set_info2` on a live item and info: lock; position, bounds
/// and (only when both components are finite) scale, converted for relative
/// coordinates or stored as given; rotation, alignment, the checked bounds
/// type, bounds alignment, crop to bounds; unlock; update.
pub fn set_info2<F: Fields>(fields: &mut F) {
    fields.lock();
    // scene_item_set_info_internal: one branch on the coordinates, then the
    // same three stores in each, the scale only when both components are
    // finite (x checked first; y only when x is).
    let store: fn(&mut F, Conversion) = if fields.absolute_coordinates() {
        F::copy
    } else {
        F::convert
    };
    store(fields, Conversion::Position);
    store(fields, Conversion::Bounds);
    if fields.scale(Axis::X).is_finite() && fields.scale(Axis::Y).is_finite() {
        store(fields, Conversion::Scale);
    }
    fields.copy_scalar(Scalar::Rotation);
    fields.copy_scalar(Scalar::Alignment);
    // The enum widens to int64_t, with or without sign by compiler; either
    // way only 0 to 6 are in the enum, so zero extension decides the same.
    let kind = valid_bounds_type(i64::from(fields.bounds_type()));
    fields.set_bounds_type(kind);
    fields.copy_scalar(Scalar::BoundsAlignment);
    // obs_sceneitem_set_info2 itself, after the helper, still locked.
    fields.copy_scalar(Scalar::CropToBounds);
    fields.unlock();
    fields.update();
}
