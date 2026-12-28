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
//!
//! Intentional differences:
//!
//! - #7737: `obs_scene_add_internal()` refuses the source of an item when it
//!   was removed. The C copied the item's data to NULL then. Here the item is
//!   left out, and goes with the group.
//! - #7738: the group can leave its scene until the scene's lock is held, by
//!   another thread or in a handler of the `"item_remove"` that is signalled
//!   first. The C took it out again and released it again. Here it is left
//!   alone.
//! - #7740: a new item comes with a reference, released once the next one is
//!   in the scene, or after the unlock.
//! - #7814: a signal handler can remove a new item while it is added or
//!   copied, on this thread, which the locks do not stop. The C used the freed
//!   item. Here nothing is copied to an item that is in no scene, and the next
//!   item goes after the last one that was still there after its copy.
//! - #7852: such a handler can remove the group, or an item of it. The C used
//!   them after their free. Here both are held. The walk ends when the group
//!   has left the scene, and goes on after the last item that is still in the
//!   group when an item has left it.

use crate::item_order::item_attached;

/// The steps of `obs_sceneitem_group_ungroup()` and
/// `obs_sceneitem_group_ungroup2()`, for non-NULL items.
pub trait Ungroup {
    /// A scene item.
    type Item: Copy;
    /// A scene, possibly NULL: the parent of an item in no scene.
    type Scene: Copy + PartialEq;
    /// An item's source.
    type Source: Copy;

    /// `item->is_group`.
    fn is_group(&self, item: Self::Item) -> bool;
    /// `scene != NULL`, for a parent that [`parent`](Self::parent) returned.
    /// Another thread can detach the item between two reads of its parent
    /// (#7738), so the parent is read once and that value is checked.
    fn exists(&self, scene: Self::Scene) -> bool;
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
    /// of `source` in `scene` after `insert_after`, with a reference for the
    /// caller; `None` for NULL (the source was removed).
    fn add_internal(
        &self,
        scene: Self::Scene,
        source: Self::Source,
        insert_after: Self::Item,
    ) -> Option<Self::Item>;
    /// `duplicate_item_data(dst, src, true, true)`.
    fn duplicate_item_data(&self, dst: Self::Item, src: Self::Item);
    /// `apply_group_transform(item, group)`: the item's transform back in
    /// the group.
    fn apply_group_transform(&self, item: Self::Item, group: Self::Item);
    /// `detach_sceneitem(item)`: unlinks it from its scene and clears its
    /// parent.
    fn detach(&self, item: Self::Item);
    /// `obs_sceneitem_addref(item)`.
    fn addref(&self, item: Self::Item);
    /// `obs_sceneitem_release(item)`: the scene's reference to the group, the
    /// caller's to a new item, or one that `addref()` took.
    fn release(&self, item: Self::Item);
    /// `signal_refresh(scene)`: `"refresh"` on the scene.
    fn signal_refresh(&self, scene: Self::Scene);
}

/// `obs_sceneitem_group_ungroup(item)` for a non-NULL item: an item that is
/// not a group, or is in no scene, is left alone.
pub fn ungroup<T: Ungroup>(t: &T, item: T::Item) {
    if !t.is_group(item) {
        return;
    }

    let scene = t.parent(item);
    if !t.exists(scene) {
        return;
    }
    let subscene = t.group_scene(item);
    t.addref(item);
    // The items of the group that were put back, each with a reference.
    let mut walked: Vec<T::Item> = Vec::new();
    // The last new item that is still in the scene, with its reference.
    let mut previous: Option<T::Item> = None;

    t.signal_item_remove(scene, item);

    t.lock(scene);

    if t.parent(item) != scene {
        t.unlock(scene);
        t.release(item);
        return;
    }

    t.lock(subscene);
    let mut last = t.first_item(subscene);
    while let Some(src) = last {
        t.addref(src);
        walked.push(src);
        t.remove_group_transform(item, src);
        if let Some(dst) = t.add_internal(scene, t.source(src), previous.unwrap_or(item)) {
            if t.parent(dst) == scene {
                t.duplicate_item_data(dst, src);
            }
            // The copy signals too, so look again.
            let done = if t.parent(dst) == scene {
                previous.replace(dst)
            } else {
                Some(dst)
            };
            if let Some(done) = done {
                t.release(done);
            }
        }
        t.apply_group_transform(src, item);

        if t.parent(item) != scene {
            break;
        }

        // `next` is read after the transform is back, as in the original.
        last = next(t, subscene, &walked);
    }
    t.unlock(subscene);

    let here = t.parent(item) == scene;
    if here {
        t.detach(item);
    }
    t.unlock(scene);

    if let Some(previous) = previous {
        t.release(previous);
    }
    for src in walked {
        t.release(src);
    }
    if here {
        // The scene's reference.
        t.release(item);
    }
    t.release(item);
}

/// The item after the last of `walked` that is still in the group, or the
/// group's first item when none is.
fn next<T: Ungroup>(t: &T, subscene: T::Scene, walked: &[T::Item]) -> Option<T::Item> {
    walked
        .iter()
        .rev()
        .find(|&&src| t.parent(src) == subscene)
        .map_or_else(|| t.first_item(subscene), |&src| t.next(src))
}

/// `obs_sceneitem_group_ungroup2(item, signal)`: a NULL item, or one with no
/// parent, is left alone; otherwise [`ungroup`], then `"refresh"` on the
/// item's scene when `signal` is true.
pub fn ungroup2<T: Ungroup>(t: &T, item: Option<T::Item>, signal: bool) {
    // The item check of obs-scene-item-order.c.h: a NULL or detached item
    // returns here (the C read through it, an intentional difference there).
    let Some(item) = item else {
        return;
    };
    let scene = t.parent(item);
    if !item_attached(true, t.exists(scene)) {
        return;
    }

    ungroup(t, item);
    if signal {
        t.signal_refresh(scene);
    }
}
