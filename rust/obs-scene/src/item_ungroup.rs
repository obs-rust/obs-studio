//! `obs_sceneitem_group_ungroup` and `obs_sceneitem_group_ungroup2` of
//! `obs-sceneitem-group-ungroup.c.h`: dissolve a group item back into its
//! scene, putting each of the group's items in the scene after the one
//! before it (the first after the group), then detaching and releasing the
//! group item.
//!
//! The safe core decides the order of the original's steps; C keeps the
//! items' and scenes' fields, the scenes' locks, the group transforms, the
//! item add and copy, the detach, the signals and the release behind
//! [`Ungroup`].

use crate::item_order::item_attached;

/// The steps of `obs_sceneitem_group_ungroup()` and
/// `obs_sceneitem_group_ungroup2()`, for non-NULL items.
pub trait Ungroup {
    /// A scene item, possibly NULL where the original passes one on
    /// unchecked (the item `obs_scene_add_internal()` returned).
    type Item: Copy;
    /// A scene, possibly NULL where the original passes one on unchecked.
    type Scene: Copy;
    /// An item's source.
    type Source: Copy;

    /// `item->is_group`.
    fn is_group(&self, item: Self::Item) -> bool;
    /// `item->parent != NULL`, the check of `obs_sceneitem_group_ungroup2()`.
    fn has_parent(&self, item: Self::Item) -> bool;
    /// `item->parent`.
    fn parent(&self, item: Self::Item) -> Self::Scene;
    /// `item->source->context.data`: the group's own scene.
    fn group_scene(&self, item: Self::Item) -> Self::Scene;
    /// `signal_item_remove(scene, item)`: `"item_remove"` on the scene.
    fn signal_item_remove(&self, scene: Self::Scene, item: Self::Item);
    /// `full_lock(scene)`: its video mutex, then its audio mutex.
    fn lock(&self, scene: Self::Scene);
    /// `full_unlock(scene)`: its audio mutex, then its video mutex.
    fn unlock(&self, scene: Self::Scene);
    /// `scene->first_item`.
    fn first_item(&self, scene: Self::Scene) -> Option<Self::Item>;
    /// `item->next`.
    fn next(&self, item: Self::Item) -> Option<Self::Item>;
    /// `item->source`.
    fn source(&self, item: Self::Item) -> Self::Source;
    /// `remove_group_transform(group, item)`: the item's transform in the
    /// group's parent scene.
    fn remove_group_transform(&self, group: Self::Item, item: Self::Item);
    /// `obs_scene_add_internal(scene, source, insert_after, 0)`: a new item
    /// of `source` in `scene` after `insert_after`.
    fn add_internal(
        &self,
        scene: Self::Scene,
        source: Self::Source,
        insert_after: Self::Item,
    ) -> Self::Item;
    /// `duplicate_item_data(dst, src, true, true)`.
    fn duplicate_item_data(&self, dst: Self::Item, src: Self::Item);
    /// `apply_group_transform(item, group)`: the item's transform back in
    /// the group.
    fn apply_group_transform(&self, item: Self::Item, group: Self::Item);
    /// `detach_sceneitem(item)`: unlinks it from its scene and clears its
    /// parent.
    fn detach(&self, item: Self::Item);
    /// `obs_sceneitem_release(item)`: the scene's reference.
    fn release(&self, item: Self::Item);
    /// `signal_refresh(scene)`: `"refresh"` on the scene.
    fn signal_refresh(&self, scene: Self::Scene);
}

/// `obs_sceneitem_group_ungroup(item)` for a non-NULL item: an item that is
/// not a group is left alone.
pub fn ungroup<T: Ungroup>(t: &T, item: T::Item) {
    if !t.is_group(item) {
        return;
    }

    let scene = t.parent(item);
    let subscene = t.group_scene(item);
    let mut insert_after = item;

    t.signal_item_remove(scene, item);

    t.lock(scene);

    t.lock(subscene);
    let mut last = t.first_item(subscene);
    while let Some(src) = last {
        t.remove_group_transform(item, src);
        let dst = t.add_internal(scene, t.source(src), insert_after);
        t.duplicate_item_data(dst, src);
        t.apply_group_transform(src, item);

        // `next` is read after the transform is back, as in the original.
        last = t.next(src);
        insert_after = dst;
    }
    t.unlock(subscene);

    t.detach(item);
    t.unlock(scene);

    t.release(item);
}

/// `obs_sceneitem_group_ungroup2(item, signal)`: a NULL item, or one with no
/// parent, is left alone; otherwise [`ungroup`], then `"refresh"` on the
/// item's scene when `signal` is true.
pub fn ungroup2<T: Ungroup>(t: &T, item: Option<T::Item>, signal: bool) {
    // The item check of obs-scene-item-order.c.h: a NULL or detached item
    // returns here (the C read through it, an intentional difference there).
    let attached = item_attached(item.is_some(), item.is_some_and(|item| t.has_parent(item)));
    let Some(item) = item.filter(|_| attached) else {
        return;
    };

    let scene = t.parent(item);
    ungroup(t, item);
    if signal {
        t.signal_refresh(scene);
    }
}
