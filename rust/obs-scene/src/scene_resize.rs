//! `resize_scene_base()`, `resize_scene()` and `resize_group()` of
//! `obs-scene-resize.c.h`: fit a scene or a group to its content. The
//! scene's render pass (when a group's child changed), the duplicate, the
//! group insert, the group add/remove and `obs_scene_reorder_items2()` call
//! them.
//!
//! The walk folds every item's box transform into the content's extent
//! ([`crate::extent`]); an empty scene stores a 0x0 size and stops there.
//! Otherwise every item is moved back by the extent's minimum (converted to
//! relative coordinates through the first item when it has them) and its
//! transform updated, and the extent's size is stored. A group does nothing
//! while its resize is deferred; when the walk ran and the group has no
//! bounding box and the scene's size did not change, it moves so the content
//! stays where it was on screen, measured with its draw transform before and
//! after a transform update (the #279 / upstream #9298 fix). Then its resize
//! flag is cleared and its transform updated.
//!
//! The safe core decides the order of the original's steps and does the
//! arithmetic; C keeps the items' and scenes' fields, the atomics, the size
//! store, the absolute-to-relative conversion and `update_item_transform()`
//! behind [`Resize`]. No intentional differences.

use obs_graphics::matrix4::Matrix4;
use obs_graphics::vec2::Vec2;

use crate::extent::Extent;

/// `OBS_BOUNDS_NONE`.
pub const BOUNDS_NONE: i32 = 0;

/// The fields and calls of the resize.
pub trait Resize {
    /// A scene item.
    type Item: Copy;
    /// A scene (or a group's scene).
    type Scene: Copy;

    /// `scene->first_item`, `None` for NULL.
    fn first_item(&mut self, scene: Self::Scene) -> Option<Self::Item>;
    /// `item->next`, `None` for NULL.
    fn next(&mut self, item: Self::Item) -> Option<Self::Item>;
    /// `item->box_transform`.
    fn box_transform(&mut self, item: Self::Item) -> Matrix4;
    /// `scene_store_size(scene, cx, cy)`.
    fn store_size(&mut self, scene: Self::Scene, cx: u32, cy: u32);
    /// `item->absolute_coordinates`.
    fn absolute_coordinates(&mut self, item: Self::Item) -> bool;
    /// `size_from_absolute(&dst, &v, item)`: `v` in the item's relative
    /// coordinates.
    fn size_from_absolute(&mut self, item: Self::Item, v: Vec2) -> Vec2;
    /// `item->pos`.
    fn pos(&mut self, item: Self::Item) -> Vec2;
    /// `item->pos = pos`.
    fn set_pos(&mut self, item: Self::Item, pos: Vec2);
    /// `update_item_transform(item, false)`.
    fn update_transform(&mut self, item: Self::Item);
    /// `group->source->context.data`: the group's scene.
    fn group_scene(&mut self, group: Self::Item) -> Self::Scene;
    /// `os_atomic_load_long(&group->defer_group_resize)`.
    fn defer_count(&mut self, group: Self::Item) -> i64;
    /// `group->bounds_type`.
    fn bounds_type(&mut self, group: Self::Item) -> i32;
    /// `group->draw_transform`.
    fn draw_transform(&mut self, group: Self::Item) -> Matrix4;
    /// `os_atomic_set_bool(&group->update_group_resize, false)`.
    fn clear_group_resize(&mut self, group: Self::Item);
}

/// `resize_scene_base(scene, &minv, &maxv, &scale)`: the content's extent,
/// or `None` (false) for an empty scene, which stores 0x0.
pub fn resize_scene_base<T: Resize>(_t: &mut T, _scene: T::Scene) -> Option<Extent> {
    todo!("#7084")
}

/// `resize_scene(scene)`.
pub fn resize_scene<T: Resize>(_t: &mut T, _scene: T::Scene) {
    todo!("#7084")
}

/// `resize_group(group, scene_resize)`; the group's scene and its parent are
/// locked by the caller.
pub fn resize_group<T: Resize>(_t: &mut T, _group: T::Item, _scene_resize: bool) {
    todo!("#7084")
}
