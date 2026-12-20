//! `obs_sceneitem_remove_internal()` of `obs-sceneitem-remove-internal.c.h`:
//! the per-item unlink (#7203), which `obs_sceneitem_remove()`, the teardown
//! walk `remove_all_items()` and the render walk's prune
//! (`update_transforms_and_prune_sources()`) run with the scene's full lock
//! held.
//!
//! It reads the item's parent first, marks the item removed, deselects it
//! (`obs_sceneitem_select(item, false)`, which signals `item_deselect` on the
//! parent when the item was selected), hides it
//! (`obs_sceneitem_set_visibility(item, false)`, no signal), detaches it from
//! the list (`detach_sceneitem()`, which clears its parent), signals
//! `item_remove` on the parent it read, then clears the show and the hide
//! transition (`obs_sceneitem_set_transition(item, show, NULL)`).
//!
//! The safe core decides the order; C keeps the item's fields, the list,
//! the signals and the public calls behind [`RemoveInternal`]. No
//! intentional differences.

/// The fields and calls of the unlink.
pub trait RemoveInternal {
    /// The item's parent scene, as read before the detach (NULL passes on
    /// unchanged).
    type Scene: Copy;
    /// A scene item.
    type Item: Copy;

    /// `item->parent`.
    fn parent(&mut self, item: Self::Item) -> Self::Scene;
    /// `item->removed = true`.
    fn set_removed(&mut self, item: Self::Item);
    /// `obs_sceneitem_select(item, selected)`.
    fn select(&mut self, item: Self::Item, selected: bool);
    /// `obs_sceneitem_set_visibility(item, visible)`.
    fn set_visibility(&mut self, item: Self::Item, visible: bool);
    /// `detach_sceneitem(item)`.
    fn detach(&mut self, item: Self::Item);
    /// `signal_item_remove(parent, item)`.
    fn signal_item_remove(&mut self, parent: Self::Scene, item: Self::Item);
    /// `obs_sceneitem_set_transition(item, show, NULL)`.
    fn clear_transition(&mut self, item: Self::Item, show: bool);
}

/// `obs_sceneitem_remove_internal(item)`.
pub fn remove_internal<T: RemoveInternal>(t: &mut T, item: T::Item) {
    let parent = t.parent(item);
    t.set_removed(item);

    t.select(item, false);
    t.set_visibility(item, false);

    t.detach(item);
    t.signal_item_remove(parent, item);

    t.clear_transition(item, true);
    t.clear_transition(item, false);
}
