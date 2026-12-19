//! The scene item coordinate wrappers of `obs-scenes-item-coords.c.h`
//! (#7344): `pos_from_absolute()`, `pos_to_absolute()`,
//! `size_from_absolute()`, `size_to_absolute()`, `item_canvas_scale()` and
//! `item_relative_scale()`, which the set_info2, bounds, info getter,
//! transform update, save and add paths of `obs-scene.c.h` call.
//!
//! Each reads the canvas size the item's relative coordinates are measured
//! against (`get_scene_dimensions()`, [`crate::scene_dimensions`]) and
//! converts with [`crate::coords`]. What this module decides:
//!
//! - the `_to_` pair nudges to a half pixel unless the item is a group or
//!   its parent is one (read after the dimensions, the parent's flag only
//!   when there is a parent); the `_from_` pair never nudges;
//! - the size pair reads only the canvas height;
//! - the scale pair keeps the scale as it is for a group item or a nested
//!   scene's item, read before anything else, with no dimension read;
//!   otherwise it rescales against the item's `scale_ref` height, read after
//!   the dimensions.
//!
//! The input vector (and `item_canvas_scale()`'s own scale) is read where
//! the original's conversion reads it, last: the dimensions, the flags and
//! the `scale_ref` height are the call's arguments, read before it. So the
//! caller's `v` is taken through a closure. C keeps the item's fields and the dimension read behind
//! [`ItemCoords`]. No intentional differences.

use obs_graphics::vec2::Vec2;

/// The reads of the coordinate wrappers.
pub trait ItemCoords {
    /// A scene item.
    type Item: Copy;

    /// `get_scene_dimensions(item, &x, &y)`: `(x, y)`.
    fn dimensions(&mut self, item: Self::Item) -> (f32, f32);
    /// `item->is_group`.
    fn is_group(&mut self, item: Self::Item) -> bool;
    /// `item->is_scene`.
    fn is_scene(&mut self, item: Self::Item) -> bool;
    /// `item->parent && item->parent->is_group`.
    fn parent_is_group(&mut self, item: Self::Item) -> bool;
    /// `item->scale`.
    fn scale(&mut self, item: Self::Item) -> Vec2;
    /// `item->scale_ref.y`.
    fn scale_ref_y(&mut self, item: Self::Item) -> f32;
}

/// `pos_from_absolute(dst, v, item)`: the relative position of the absolute
/// `v`.
pub fn pos_from_absolute<T: ItemCoords>(
    t: &mut T,
    item: T::Item,
    v: impl FnOnce() -> Vec2,
) -> Vec2 {
    let _ = (t, item, v);
    todo!("#7344")
}

/// `pos_to_absolute(dst, v, item)`: the absolute position of the relative
/// `v`.
pub fn pos_to_absolute<T: ItemCoords>(t: &mut T, item: T::Item, v: impl FnOnce() -> Vec2) -> Vec2 {
    let _ = (t, item, v);
    todo!("#7344")
}

/// `size_from_absolute(dst, v, item)`: the relative size of the absolute
/// `v`.
pub fn size_from_absolute<T: ItemCoords>(
    t: &mut T,
    item: T::Item,
    v: impl FnOnce() -> Vec2,
) -> Vec2 {
    let _ = (t, item, v);
    todo!("#7344")
}

/// `size_to_absolute(dst, v, item)`: the absolute size of the relative `v`.
pub fn size_to_absolute<T: ItemCoords>(t: &mut T, item: T::Item, v: impl FnOnce() -> Vec2) -> Vec2 {
    let _ = (t, item, v);
    todo!("#7344")
}

/// `item_canvas_scale(dst, item)`: the item's scale on the current canvas.
pub fn item_canvas_scale<T: ItemCoords>(t: &mut T, item: T::Item) -> Vec2 {
    let _ = (t, item);
    todo!("#7344")
}

/// `item_relative_scale(dst, v, item)`: the scale `v` back on the item's
/// reference canvas.
pub fn item_relative_scale<T: ItemCoords>(
    t: &mut T,
    item: T::Item,
    v: impl FnOnce() -> Vec2,
) -> Vec2 {
    let _ = (t, item, v);
    todo!("#7344")
}
