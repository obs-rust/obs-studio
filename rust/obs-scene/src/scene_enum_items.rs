//! `obs_scene_enum_items` of `obs-scene-enum-items.c.h`: walks a scene's
//! items, handing each to a callback, under the scene's full lock.
//!
//! The safe core decides the original's steps and their order: the lock, a
//! snapshot of the item list holding a reference on every item, the visits
//! (skipping an item no longer in the scene's list, read before anything
//! else of it, or already marked removed; a callback returning false stops
//! the walk), the releases and the unlock. C keeps the lock, the item links,
//! the `removed` flag and the references behind [`Walk`], so no layout is
//! mirrored.

/// The steps of `obs_scene_enum_items()` for one non-NULL scene and callback.
pub trait Walk {
    /// A scene item.
    type Item: Copy + PartialEq;
    /// `full_lock(scene)`: the scene's video, then audio mutex (recursive).
    fn lock(&mut self);
    /// `full_unlock(scene)`.
    fn unlock(&mut self);
    /// `scene->first_item`.
    fn first(&mut self) -> Option<Self::Item>;
    /// `item->next`, for an item in the scene's list.
    fn next(&mut self, item: Self::Item) -> Option<Self::Item>;
    /// `obs_sceneitem_addref(item)`.
    fn addref(&mut self, item: Self::Item);
    /// `obs_sceneitem_release(item)`.
    fn release(&mut self, item: Self::Item);
    /// `item->removed`, for an item in the scene's list.
    fn removed(&mut self, item: Self::Item) -> bool;
    /// `callback(scene, item, param)`; false stops the walk.
    fn visit(&mut self, item: Self::Item) -> bool;
}

/// `scene_has_item(scene, item)`: whether `item` is in the scene's list,
/// comparing pointers and following the links of the scene's own items only.
/// Called with the scene locked.
pub fn scene_has_item<T: Walk>(_walk: &mut T, _item: T::Item) -> bool {
    todo!("#6066 GREEN")
}

/// `obs_scene_enum_items(scene, callback, param)`; `None` is a NULL scene or
/// callback, which calls nothing.
pub fn enum_items<T: Walk>(_walk: Option<&mut T>) {
    todo!("#6066 GREEN")
}
