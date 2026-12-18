//! `remove_all_items()` of `obs-scenes-remove-all-items.c.h`: the walk that
//! empties a scene (#7184), run by the scene and group types' destroy
//! (`scene_destroy()`) and by `scene_load()`.
//!
//! Under the scene's full lock (video, then audio) the walk goes over the
//! items in list order: it reads an item's next first, then unlinks the item
//! (`obs_sceneitem_remove_internal()`, which signals `item_remove` and
//! clears the item's links) and keeps it. After the unlock (audio, then
//! video) it releases the kept items in the same order
//! (`obs_sceneitem_release()`), so no release, and no source destroy it
//! leads to, runs under the scene's locks.
//!
//! The safe core decides the walk, the order and the release list; C keeps
//! the scene's and items' fields, the locks, the unlink and the release
//! behind [`RemoveAllItems`]. No intentional differences.

/// The fields and calls of the walk.
pub trait RemoveAllItems {
    /// A scene (or a group's scene).
    type Scene: Copy;
    /// A scene item.
    type Item: Copy;

    /// `full_lock(scene)`.
    fn full_lock(&mut self, scene: Self::Scene);
    /// `full_unlock(scene)`.
    fn full_unlock(&mut self, scene: Self::Scene);
    /// `scene->first_item`, `None` for NULL.
    fn first_item(&mut self, scene: Self::Scene) -> Option<Self::Item>;
    /// `item->next`, `None` for NULL.
    fn next(&mut self, item: Self::Item) -> Option<Self::Item>;
    /// `obs_sceneitem_remove_internal(item)`.
    fn remove_internal(&mut self, item: Self::Item);
    /// `obs_sceneitem_release(item)`.
    fn release(&mut self, item: Self::Item);
}

/// `remove_all_items(scene)`.
pub fn remove_all_items<T: RemoveAllItems>(t: &mut T, scene: T::Scene) {
    let mut items = Vec::new();

    t.full_lock(scene);
    let mut item = t.first_item(scene);
    while let Some(del_item) = item {
        item = t.next(del_item);
        t.remove_internal(del_item);
        items.push(del_item);
    }
    t.full_unlock(scene);

    for item in items {
        t.release(item);
    }
}
