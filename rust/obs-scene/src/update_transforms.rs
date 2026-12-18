//! `update_transforms_and_prune_sources()` of
//! `obs-scenes-update-transforms.c.h`: the per-frame walk that
//! `scene_video_render()` runs under a top-level scene's video lock
//! (#7178).
//!
//! The walk goes over the scene's items in list order. An item whose source
//! was removed is unlinked (`obs_sceneitem_remove_internal()`), handed to the
//! caller's release list and turns the group rebuild on; the next item is
//! read before the unlink. A group item's own scene is walked first, under
//! that scene's video lock, with the group item as its group and the same
//! scene size flag. Then an item that needs it
//! (`item_needs_transform_update()`) gets its transform computed again with
//! its texture updated (`update_item_transform(item, true)`), which turns the
//! group rebuild on. When the walk was for a group's scene and the rebuild
//! is on, or the group item was already flagged `update_group_resize`, the
//! group is resized (`resize_group()`) with the scene size flag. A walk with
//! no group never reads a flag and never resizes.
//!
//! The safe core decides the walk, the order and the branches; C keeps the
//! items' fields, the locks, the removal, the release list, the transform
//! test and update and the resize behind [`UpdateTransforms`]. No
//! intentional differences.

/// The fields and calls of the walk.
pub trait UpdateTransforms {
    /// A scene (or a group's scene).
    type Scene: Copy;
    /// A scene item.
    type Item: Copy;

    /// `scene->first_item`, `None` for NULL.
    fn first_item(&mut self, scene: Self::Scene) -> Option<Self::Item>;
    /// `item->next`, `None` for NULL.
    fn next(&mut self, item: Self::Item) -> Option<Self::Item>;
    /// `os_atomic_load_bool(&group->update_group_resize)`.
    fn update_group_resize(&mut self, group: Self::Item) -> bool;
    /// `obs_source_removed(item->source)`.
    fn source_removed(&mut self, item: Self::Item) -> bool;
    /// `obs_sceneitem_remove_internal(item)`.
    fn remove_internal(&mut self, item: Self::Item);
    /// `da_push_back(*remove_items, &item)`.
    fn push_removed(&mut self, item: Self::Item);
    /// `item->is_group`.
    fn is_group(&mut self, item: Self::Item) -> bool;
    /// `item->source->context.data`, the group item's own scene.
    fn group_scene(&mut self, item: Self::Item) -> Self::Scene;
    /// `pthread_mutex_lock(&scene->video_mutex)`.
    fn video_lock(&mut self, scene: Self::Scene);
    /// `pthread_mutex_unlock(&scene->video_mutex)`.
    fn video_unlock(&mut self, scene: Self::Scene);
    /// `item_needs_transform_update(item, scene_size_changed)`.
    fn needs_transform_update(&mut self, item: Self::Item, scene_size_changed: bool) -> bool;
    /// `update_item_transform(item, true)`.
    fn update_item_transform(&mut self, item: Self::Item);
    /// `resize_group(group, scene_size_changed)`.
    fn resize_group(&mut self, group: Self::Item, scene_size_changed: bool);
}

/// `update_transforms_and_prune_sources(scene, remove_items, group,
/// scene_size_changed)`, with the caller holding `scene`'s video lock.
pub fn update_transforms<T: UpdateTransforms>(
    t: &mut T,
    scene: T::Scene,
    group: Option<T::Item>,
    scene_size_changed: bool,
) {
    let mut item = t.first_item(scene);
    let mut rebuild_group = group.is_some_and(|g| t.update_group_resize(g));

    while let Some(current) = item {
        if t.source_removed(current) {
            item = t.next(current);
            t.remove_internal(current);
            t.push_removed(current);
            rebuild_group = true;
            continue;
        }

        if t.is_group(current) {
            let group_scene = t.group_scene(current);
            t.video_lock(group_scene);
            update_transforms(t, group_scene, Some(current), scene_size_changed);
            t.video_unlock(group_scene);
        }

        if t.needs_transform_update(current, scene_size_changed) {
            t.update_item_transform(current);
            rebuild_group = true;
        }

        item = t.next(current);
    }

    if let Some(g) = group.filter(|_| rebuild_group) {
        t.resize_group(g, scene_size_changed);
    }
}
