//! Safe core of `libobs/obs-scene-item-set-order-position.c.h`:
//! `obs_sceneitem_set_order_position()`, which moves a scene item to a
//! position counted from the bottom of its parent scene's list.
//!
//! It runs over the seams of [`crate::item_set_order`] (the parent
//! reference, the full lock, `detach_sceneitem()`, `attach_sceneitem()`,
//! the links and `signal_reorder()`, all C-owned), plus the scene's first
//! item read after the detach. Where the item goes is
//! [`crate::item_order::position`], the rule the C asks through
//! `obs_scene_item_order_position()`.

use crate::item_set_order::SetOrderScene;

/// The scene list of [`SetOrderScene`] and its head.
pub trait SetOrderPositionScene: SetOrderScene {
    /// `scene->first_item`: the bottom item, under the lock.
    fn first(&mut self, scene: Self::Scene) -> Option<Self::Item>;
}

/// `obs_sceneitem_set_order_position()`.
pub fn set_order_position<S: SetOrderPositionScene>(
    _scene_list: &mut S,
    _item: Option<S::Item>,
    _position: i32,
) {
    todo!("RED: obs_sceneitem_set_order_position")
}
