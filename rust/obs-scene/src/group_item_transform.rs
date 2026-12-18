//! `get_ungrouped_transform()`, `remove_group_transform()` and
//! `apply_group_transform()` of `obs-scenes-group-item-transform.c.h`
//! (#7234): an item's position, scale and rotation carried out of a group's
//! space into the scene that holds the group, and back in.
//!
//! A relative item is converted to pixels first (size, then position) and
//! back after (size, then position again); an absolute item skips both
//! conversions. `absolute_coordinates` is read once before and once after
//! the fold, as in the original. Taking an item out folds the group's draw
//! transform and adds the group's rotation; putting it in folds the inverse
//! and subtracts the rotation. `remove_group_transform()` does nothing for
//! an item without a parent or a missing group, and both it and
//! `apply_group_transform()` write the item back and update its transform
//! (`update_item_transform(item, false)`).
//!
//! The safe core decides the order. C keeps the item and group fields, the
//! coordinate conversions of `obs-scene.c.h`, `matrix4_inv()`,
//! `obs_scene_group_transform()` and `update_item_transform()` behind
//! [`GroupItemTransform`]. No intentional differences.

use obs_graphics::vec2::Vec2;

/// An item's position, scale and rotation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Xform {
    pub pos: Vec2,
    pub scale: Vec2,
    pub rot: f32,
}

/// The fields and calls the three functions use.
pub trait GroupItemTransform {
    /// A scene item (the group's item too).
    type Item: Copy;
    /// A draw transform.
    type Matrix: Copy;

    /// `item->absolute_coordinates`.
    fn absolute_coordinates(&mut self, item: Self::Item) -> bool;
    /// `item->parent != NULL`.
    fn has_parent(&mut self, item: Self::Item) -> bool;
    /// `item->pos`, `item->scale` and `item->rot`.
    fn item_xform(&mut self, item: Self::Item) -> Xform;
    /// Writes `item->pos`, `item->scale` and `item->rot`.
    fn set_item_xform(&mut self, item: Self::Item, x: Xform);
    /// `size_to_absolute(&dst, &v, item)`.
    fn size_to_absolute(&mut self, v: Vec2, item: Self::Item) -> Vec2;
    /// `pos_to_absolute(&dst, &v, item)`.
    fn pos_to_absolute(&mut self, v: Vec2, item: Self::Item) -> Vec2;
    /// `size_from_absolute(&dst, &v, item)`.
    fn size_from_absolute(&mut self, v: Vec2, item: Self::Item) -> Vec2;
    /// `pos_from_absolute(&dst, &v, item)`.
    fn pos_from_absolute(&mut self, v: Vec2, item: Self::Item) -> Vec2;
    /// `group->draw_transform`.
    fn draw_transform(&mut self, group: Self::Item) -> Self::Matrix;
    /// `matrix4_inv(&dst, &m)` (its result unused, as in the original).
    fn invert(&mut self, m: Self::Matrix) -> Self::Matrix;
    /// `group->rot`.
    fn group_rot(&mut self, group: Self::Item) -> f32;
    /// `obs_scene_group_transform(&m, &pos, &scale, &rot, rot_delta)`.
    fn fold(&mut self, m: Self::Matrix, x: Xform, rot_delta: f32) -> Xform;
    /// `update_item_transform(item, false)`.
    fn update_transform(&mut self, item: Self::Item);
}

/// `get_ungrouped_transform(group, item, &pos, &scale, &rot)`: `x` taken
/// out of `group`, converted with `item`'s coordinates.
pub fn ungrouped<T: GroupItemTransform>(
    _t: &mut T,
    _group: T::Item,
    _item: T::Item,
    _x: Xform,
) -> Xform {
    todo!("#7234 GREEN")
}

/// `remove_group_transform(group, item)`.
pub fn remove<T: GroupItemTransform>(_t: &mut T, _group: Option<T::Item>, _item: T::Item) {
    todo!("#7234 GREEN")
}

/// `apply_group_transform(item, group)`.
pub fn apply<T: GroupItemTransform>(_t: &mut T, _item: T::Item, _group: T::Item) {
    todo!("#7234 GREEN")
}
