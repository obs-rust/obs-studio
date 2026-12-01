//! `scene_enum_sources` of `obs-scene-enum-sources.c.h`, with its wrappers
//! `scene_enum_active_sources()` and `scene_enum_all_sources()`: the
//! `enum_active_sources` and `enum_all_sources` callbacks of the scene and
//! group source types, which hand each item's transitions and source to a
//! callback, with the scene's own source as the parent, under the scene's
//! full lock.
//!
//! The safe core decides the original's steps and their order: the lock, the
//! walk from the first item reading each item's `next` before its callbacks
//! (a callback may remove the current item), a reference held on the item
//! across its callbacks, which transitions and whether the source are
//! reported, and the unlock. C keeps the lock, the item links and fields, the
//! running check and the references behind [`Walk`], so no layout is
//! mirrored.

/// The steps of `scene_enum_sources()` for one scene and callback.
pub trait Walk {
    /// A scene item.
    type Item: Copy;
    /// A non-NULL source; `None` stands for NULL.
    type Source: Copy;
    /// `full_lock(scene)`: the scene's video, then audio mutex (recursive).
    fn lock(&mut self);
    /// `full_unlock(scene)`.
    fn unlock(&mut self);
    /// `scene->first_item`.
    fn first(&mut self) -> Option<Self::Item>;
    /// `item->next`.
    fn next(&mut self, item: Self::Item) -> Option<Self::Item>;
    /// `obs_sceneitem_addref(item)`.
    fn addref(&mut self, item: Self::Item);
    /// `obs_sceneitem_release(item)`.
    fn release(&mut self, item: Self::Item);
    /// `item->show_transition`.
    fn show_transition(&mut self, item: Self::Item) -> Option<Self::Source>;
    /// `item->hide_transition`.
    fn hide_transition(&mut self, item: Self::Item) -> Option<Self::Source>;
    /// `scene_transition_active(transition)`: `transitioning_audio` or
    /// `transitioning_video`; false for NULL.
    fn running(&mut self, transition: Option<Self::Source>) -> bool;
    /// `os_atomic_load_long(&item->active_refs) > 0`.
    fn active(&mut self, item: Self::Item) -> bool;
    /// `item->source`.
    fn source(&mut self, item: Self::Item) -> Option<Self::Source>;
    /// `enum_callback(scene->source, child, param)`.
    fn visit(&mut self, child: Option<Self::Source>);
}

/// `scene_enum_sources(data, enum_callback, param, active)`.
pub fn enum_sources<T: Walk>(walk: &mut T, active: bool) {
    let _ = (walk, active);
    todo!("#6071 GREEN")
}
