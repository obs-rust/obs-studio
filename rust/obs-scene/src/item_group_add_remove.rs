//! `obs_sceneitem_group_add_item` and `obs_sceneitem_group_remove_item` of
//! `obs-sceneitem-group-add-remove.c.h`: move an existing item into a group
//! (first in the group's list) or back out of it (first in the group's
//! parent scene), keeping where it is drawn.
//!
//! The safe core decides the order of the original's steps; C keeps the
//! items' and scenes' fields, the scenes' locks, the recursion check and its
//! warning, the group transforms, the detach and attach, the active-child
//! move, the group resize and the signal behind [`GroupMove`].
//!
//! Intentional difference (#7738): the C reads the parents of the item and of
//! the group before the locks only, and moved an item that another thread had
//! removed by then. Here they are read again under the locks, and the call
//! does nothing when the item or the group has left. A group in no scene is
//! left alone; the C locked a NULL scene.

use crate::item_order::{add_item_allowed, remove_item_allowed};

/// The steps of `obs_sceneitem_group_add_item()` and
/// `obs_sceneitem_group_remove_item()`, for non-NULL items.
pub trait GroupMove {
    /// A scene item.
    type Item: Copy;
    /// A scene, possibly NULL where the original passes one on unchecked (a
    /// detached item's or group's parent).
    type Scene: Copy + PartialEq;

    /// `item->is_group`.
    fn is_group(&self, item: Self::Item) -> bool;
    /// `scene != NULL`, for a parent that [`parent`](Self::parent) returned.
    /// Another thread can detach the item between two reads of its parent
    /// (#7738), so the parent is read once and that value is checked.
    fn exists(&self, scene: Self::Scene) -> bool;
    /// `item->parent`.
    fn parent(&self, item: Self::Item) -> Self::Scene;
    /// `group->source->context.data`: the group's own scene.
    fn group_scene(&self, group: Self::Item) -> Self::Scene;
    /// `move_would_recurse(to, item)`: the item is the scene `to` belongs to,
    /// or contains it.
    fn would_recurse(&self, to: Self::Scene, item: Self::Item) -> bool;
    /// The original's `LOG_WARNING` "Not adding '<item>' to group '<group>':
    /// it contains the group", with both sources' names.
    fn warn_recurse(&self, item: Self::Item, group: Self::Item);
    /// `full_lock(scene)`: its video mutex, then its audio mutex.
    fn lock(&self, scene: Self::Scene);
    /// `full_unlock(scene)`: its audio mutex, then its video mutex.
    fn unlock(&self, scene: Self::Scene);
    /// `remove_group_transform(group, item)`: the item's transform in the
    /// group's parent scene (nothing for an item with no parent).
    fn remove_group_transform(&self, group: Self::Item, item: Self::Item);
    /// `detach_sceneitem(item)`: unlinks it from its scene and clears its
    /// parent.
    fn detach(&self, item: Self::Item);
    /// `attach_sceneitem(scene, item, NULL)`: links it first in `scene`.
    fn attach(&self, scene: Self::Scene, item: Self::Item);
    /// `move_active_child(from, to, item)`: the source's active-child link
    /// follows the item when the scenes differ and the item is active.
    fn move_active_child(&self, from: Self::Scene, to: Self::Scene, item: Self::Item);
    /// `apply_group_transform(item, group)`: the item's transform in the
    /// group.
    fn apply_group_transform(&self, item: Self::Item, group: Self::Item);
    /// `resize_group(group, false)`.
    fn resize_group(&self, group: Self::Item);
    /// `signal_refresh(scene)`: `"refresh"` on the scene.
    fn signal_refresh(&self, scene: Self::Scene);
}

/// `obs_sceneitem_group_add_item(group, item)`: a NULL group, a group item
/// that is not a group or a NULL item is left alone, in that order of
/// checks; so is an item that is not in the group's scene, or that contains
/// the group (with a warning).
pub fn add_item<T: GroupMove>(t: &T, group: Option<T::Item>, item: Option<T::Item>) {
    let Some(group) = group else {
        return;
    };
    if !t.is_group(group) {
        return;
    }
    let Some(item) = item else {
        return;
    };

    let scene = t.parent(group);
    if !t.exists(scene) {
        return;
    }
    let group_scene = t.group_scene(group);

    if !add_item_allowed(&t.parent(item), &scene, &group_scene) {
        return;
    }

    if t.would_recurse(group_scene, item) {
        t.warn_recurse(item, group);
        return;
    }

    t.lock(scene);
    t.lock(group_scene);

    if t.parent(group) != scene || t.parent(item) != scene {
        t.unlock(group_scene);
        t.unlock(scene);
        return;
    }

    t.remove_group_transform(group, item);

    t.detach(item);
    t.attach(group_scene, item);
    t.move_active_child(scene, group_scene, item);

    t.apply_group_transform(item, group);

    t.resize_group(group);

    t.unlock(group_scene);
    t.unlock(scene);

    t.signal_refresh(scene);
}

/// `obs_sceneitem_group_remove_item(group, item)`: a NULL item, a NULL
/// group or a group item that is not a group is left alone, in that order
/// of checks; so is an item that is not in the group (the item check of
/// `obs-scene-item-order.c.h`; the C moved it anyway, an intentional
/// difference there).
pub fn remove_item<T: GroupMove>(t: &T, group: Option<T::Item>, item: Option<T::Item>) {
    let Some(item) = item else {
        return;
    };
    let Some(group) = group else {
        return;
    };
    if !t.is_group(group) {
        return;
    }

    let group_scene = t.parent(item);
    let scene = t.parent(group);
    if !t.exists(scene) {
        return;
    }

    if !remove_item_allowed(group_scene == t.group_scene(group)) {
        return;
    }

    t.lock(scene);
    t.lock(group_scene);

    if t.parent(group) != scene || t.parent(item) != group_scene {
        t.unlock(group_scene);
        t.unlock(scene);
        return;
    }

    t.remove_group_transform(group, item);

    t.detach(item);
    t.attach(scene, item);
    t.move_active_child(group_scene, scene, item);

    t.resize_group(group);

    t.unlock(group_scene);
    t.unlock(scene);

    t.signal_refresh(scene);
}
